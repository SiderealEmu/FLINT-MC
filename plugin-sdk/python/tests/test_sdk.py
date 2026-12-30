"""The SDK as a plugin uses it, with a server that only writes down what it is asked."""

import importlib
import json
import re
import time
import unittest
from types import SimpleNamespace

from harness import Run


def text(asked, name="log"):
    return "\n".join(str(values[-1]) for what, *values in asked if what == name)


class Says(unittest.TestCase):
    """What a plugin says becomes what the server takes."""

    def setUp(self):
        self.run_ = Run("from flint_plugin import *", dimensions=[])
        self.run_.enable()
        self.server, self.t = self.run_.sdk.server, self.run_.types

    def sent(self, name, /, *values, **named):
        getattr(self.server, name)(*values, **named)
        ((what, *given),) = self.run_.take()
        self.assertEqual(what, name)
        return given

    def test_shorter_ways(self):
        t = self.t
        steve = self.run_.player()
        self.assertEqual(self.sent("send_message", steve, "hi"), [1, "hi"])
        self.assertEqual(self.sent("broadcast", 5), ["5"])
        self.assertEqual(self.sent("give_item", 1, "stone"), [1, t.ItemStack("stone", 1)])
        self.assertEqual(self.sent("give_item", 1, {"id": "stone", "count": 3})[1].count, 3)
        here = t.BlockPos(1, 64, -3)
        self.assertEqual((here.dimension, here.x), (t.Dimension.OVERWORLD, 1))
        for place in [(1, 64, -3), (1.5, 64.0, -2.5), here, t.Location(1.5, 64, -2.5, 90, 0), {"x": 1, "y": 64, "z": -3}, [1, 64, -3]]:
            self.assertEqual(self.sent("block", place), [here], place)
        there = t.BlockPos(1, 64, -3, "nether")
        self.assertEqual(self.sent("block", (1, 64, -3, "nether")), [t.BlockPos(1, 64, -3, t.Dimension.NETHER)])
        self.assertEqual(self.sent("block", there), self.sent("block", t.BlockPos(t.Dimension.NETHER, 1, 64, -3)))
        self.assertEqual(self.sent("read_chunk", (4, 5, "the-end")), [t.ChunkPos(4, 5, t.Dimension.THE_END)])
        self.assertEqual(self.sent("log", "warn", "x"), [t.LogLevel.WARN, "x"])
        self.assertEqual(self.sent("http_send", {"method": "GET", "url": "u", "headers": {"A": "b"}, "body": {"a": 1}})[0].headers, [("A", "b")])

    def test_whoever_is_somewhere_is_a_place(self):
        t, steve = self.t, self.run_.player()
        at = steve.location
        self.assertEqual(self.sent("block", steve), self.sent("block", at))
        self.assertEqual(self.sent("spawn_entity", "pig", steve)[1], at)
        # The other way round, as elsewhere.
        self.assertEqual(self.sent("spawn_entity", steve, "pig")[:2], ["pig", at])
        self.assertEqual(self.sent("drop_item", at, {"id": "bread", "count": 2})[1], at)
        self.assertEqual(self.sent("set_block", "stone", (1, 2, 3))[1], "stone")
        # Three numbers are a place.
        self.assertEqual(self.sent("teleport", 3, 1, 2.5, 3), self.sent("teleport", 3, (1, 2.5, 3)))
        self.assertEqual(self.sent("set_block", 1, 2, 3, "stone"), self.sent("set_block", (1, 2, 3), "stone"))
        self.assertEqual(self.sent("drop_item", 1, 2, 3, "bread"), self.sent("drop_item", "bread", (1, 2, 3)))
        self.assertEqual(self.sent("drop_item", "bread", 1, 2, 3), self.sent("drop_item", "bread", (1, 2, 3)))
        self.assertEqual(self.sent("spawn_particle", "flame", 1, 2, 3), self.sent("spawn_particle", "flame", (1, 2, 3)))
        self.assertEqual(self.sent("spawn_particle", "flame", 1, 2, 3, 5), self.sent("spawn_particle", "flame", (1, 2, 3), count=5))
        with self.assertRaises(TypeError):
            self.sent("teleport", 3, 1, 2)
        for wrong in (("drop_item", "a", "b"), ("drop_item", at, at), ("set_block", (1, 2, 3), None)):
            with self.assertRaises(TypeError):
                self.sent(*wrong)
        self.assertEqual(self.sent("walk_to", 3, steve)[1:], [t.Vec3(at.x, at.y, at.z), 1.0])
        self.assertEqual(self.sent("join_team", "red", steve), ["Steve", "red"])
        self.assertEqual(self.sent("send_message", "Hi", steve), [1, "Hi"])
        self.assertEqual(self.sent("set_score", "kills", steve, 3), ["Steve", "kills", 3])
        self.assertEqual(self.sent("give_item", {"id": "bread"}, steve)[0], 1)

    def test_who_may_see_something_are_players_or_their_uuids(self):
        steve = self.run_.player()
        self.assertEqual(self.sent("set_seen_by", 3, [steve, "u-8"])[1], [steve.uuid, "u-8"])
        self.assertEqual(self.sent("set_seen_by", 3, steve)[1], [steve.uuid])
        self.assertIsNone(self.sent("set_seen_by", 3)[1])
        self.assertEqual(self.sent("keep_out_of_view", 3, (steve,))[1], [steve.uuid])
        self.assertEqual(self.sent("keep_out_of_view", 3)[1], [])

    def test_a_blocks_state_can_stand_beside_it(self):
        at = (1, 2, 3)
        for values, named, block in [
            ((at, "oak_stairs"), {"facing": "east", "waterlogged": True}, "oak_stairs[facing=east,waterlogged=true]"),
            ((at, "oak_stairs[half=top]", {"facing": "east"}), {}, "oak_stairs[half=top,facing=east]"),
            ((at, at, "wheat"), {"age": 7}, "wheat[age=7]"),
        ]:
            self.assertEqual(self.sent("fill_blocks" if len(named) == 1 and "age" in named else "set_block", *values, **named)[-1], block)

    def test_what_a_mob_is_like_can_be_named(self):
        at = (1, 2, 3)
        self.assertEqual(self.sent("spawn_entity", "zombie", at, name="Bob", health=40)[-1], '{"name":"Bob","health":40}')
        self.assertEqual(self.sent("spawn_entity", "zombie", at, {"name": "Bob"}, health=40)[-1], '{"name":"Bob","health":40}')
        self.assertEqual([self.sent("spawn_entity", "zombie", at)[-1], self.sent("merge_entity_data", 3, ai=False)[-1]], [None, '{"ai":0b}'])
        for wrong, said in [((at, "{NoAI:1b}"), "health.: that belongs in the data, which is"), ((at, None, 5), "takes 3 values")]:
            with self.assertRaisesRegex(TypeError, said):
                self.sent("spawn_entity", "zombie", *wrong, health=5)
        with self.assertRaisesRegex(TypeError, "^merge_entity_data takes data as well: id, data"):
            self.sent("merge_entity_data", 3)

    def test_colours_have_names(self):
        for said, is_ in [("black", 0), ("Light Blue", 0x3AB3DA), ("#ff8800", 0xFF8800), (0xFF, 0xFF)]:
            self.assertEqual(self.sent("fade_screen", 1, said, 1, 2, 3)[1], is_)
        with self.assertRaisesRegex(TypeError, "^fade_screen: color is 'rouge', not a colour: 'red', '#ff8800' or 0xFF8800"):
            self.sent("fade_screen", 1, "rouge", 1, 2, 3)
        # Leather is as red as red dye.
        self.assertEqual(self.sent("give_item", 1, {"id": "leather_boots", "color": "red"})[1].components, '{"minecraft:dyed_color":11546150}')
        self.assertEqual(self.sent("give_item", 1, self.t.ItemStack("leather_boots", color="dark_red"))[1].components, '{"minecraft:dyed_color":11141120}')

    def test_what_a_camera_looks_at_and_the_middle_of_a_border(self):
        t, steve = self.t, self.run_.player()
        ahead, down = self.sent("move_camera", 1, [t.CameraShot((0, 64, 0), look_at=(0, 64, 10)), {"at": (1, 90, 2), "look_at": (1, 64, 2), "ticks": "1s"}])[1]
        self.assertEqual([(shot.at.y, shot.at.yaw, shot.at.pitch, shot.ticks) for shot in (ahead, down)], [(64, 0, 0, 0), (90, 0, 90, 20)])
        self.assertEqual(t.CameraShot((0, 64, 0), look_at=steve).at.y, 64)
        with self.assertRaisesRegex(TypeError, "did you mean at?"):
            self.sent("move_camera", 1, [{"position": (0, 64, 0)}])
        with self.assertRaisesRegex(TypeError, "unexpected keyword argument 'look'"):
            t.CameraShot((0, 64, 0), look=steve)
        for border in ({"center": (10, -20), "size": 100}, t.Border(size=100, center=(10, -20)), t.Border(size=100, center=t.Location(10, 64, -20))):
            to = self.sent("set_border", "overworld", border)[1]
            self.assertEqual((to.center_x, to.center_z, to.size), (10, -20, 100))

    def test_a_building_is_turned_by_degrees(self):
        turned = lambda turn: self.sent("place_template", "house", (0, 64, 0), {"turn": turn})[-1].turn.name
        self.assertEqual([turned(by) for by in (90, -90, "180", 360, "left")], ["RIGHT", "LEFT", "AROUND", "NONE", "LEFT"])
        for wrong, said in [({"turn": 45}, "turn is 45, not one of"), ({"rotation": 90}, "did you mean turn?")]:
            with self.assertRaisesRegex(TypeError, said):
                self.sent("place_template", "house", (0, 64, 0), wrong)

    def test_a_question_and_a_menu_with_no_more_than_a_title_and_what_is_in_them(self):
        run = Run(
            '''
            from flint_plugin import *

            @command
            async def asks(player: Player):
                await player.ask("Sure?")
            @command
            async def joins(player: Player):
                await player.ask("Sure?", yes="Join")
            @command
            async def goes(player: Player):
                await ask(player, "Where to?", ["Home", "Spawn"])
            @command
            async def pays(player: Player):
                await ask(player, {"title": "Sure?", "body": "It costs 5"}, no="Never")
            @command
            async def costs(player: Player):
                await ask(player, "Sure?", body="5")
            @command
            def shows(player: Player):
                player.open_menu("Shop", ["bread", "apple"])
                player.open_menu("Shop", {13: "bread"}, lambda: None)
                open_menu(player, "Shop", 2, ["bread"])
                open_menu(player, ItemMenu("Shop", 3, items=["bread"]), on_click=lambda: None)
            ''',
            show_form=lambda player, form: 1,
            show_menu=lambda player, menu: 1,
        )
        run.enable()
        steve, F = run.player(), run.types.Form
        forms = [run.command(name, steve)[0][2] for name in ("asks", "joins", "goes", "pays")]
        self.assertEqual([type(form) for form in forms], [F.Confirm, F.Confirm, F.Buttons, F.Confirm])
        self.assertEqual([(form.value.title, form.value.body) for form in forms], [("Sure?", ""), ("Sure?", ""), ("Where to?", ""), ("Sure?", "It costs 5")])
        self.assertEqual(run.command("costs", steve)[0][2], F.Confirm(run.types.ConfirmForm("Sure?", "5")))
        self.assertEqual((forms[1].value.yes, forms[2].value.buttons, forms[3].value.no), ("Join", ["Home", "Spawn"], "Never"))
        menus = [call[2] for call in run.command("shows", steve)]
        self.assertEqual([(menu.title, menu.rows, [(one.slot, one.item.id) for one in menu.items]) for menu in menus], [
            ("Shop", 1, [(0, "bread"), (1, "apple")]), ("Shop", 2, [(13, "bread")]), ("Shop", 2, [(0, "bread")]), ("Shop", 3, [(0, "bread")]),
        ])  # fmt: skip

    def test_words_as_the_game_has_them(self):
        run = Run(
            '''
            from flint_plugin import *

            YES = {"text": "[yes]", "color": "green", "bold": True, "click_event": {"action": "run_command", "command": "/yes"}, "hover_event": {"action": "show_text", "value": {"text": "Go", "color": "gold"}}}

            @on.join
            def join(player):
                player.send_message({"text": "Hi ", "color": "#eb7010", "extra": ["there ", {"text": "you", "color": "aqua", "italic": True}]})
                player.send_message({"text": "Will you? ", "extra": [YES]})
                player.send_message(["Will you? ", {"text": "[rules]", "clickEvent": {"action": "open_url", "value": "https://example.org"}}])
                player.send_message(message=[{"text": "[no]", "color": "red", "click": "/no"}, " or"])
                server.send_parts(player, ["Well? ", YES, {"text": "[write]", "click": {"suggest_command": "/msg"}}])
                player.send_message([MessagePart("Hm ", hover="?"), "yes"])
                server.broadcast(["one", "two"])
                server.broadcast({"text": "all", "color": "dark_red"})
                player.send_title({"text": "Boss", "color": "dark purple"}, "here")
                player.give_item({"id": "stick", "name": {"text": "Wand", "color": "gold"}, "lore": [{"text": "old", "italic": True}, "thing"]})
                player.send_message({"text": 5, "x": 1})
            @command
            def ask():
                return YES
            @command
            def say():
                return {"text": "said", "color": "red"}
            @command
            def wrong(player: Player):
                player.send_message({"text": "x", "click_event": {"action": "change_page", "value": "2"}})
            @command
            def colour(player: Player):
                player.send_message({"text": "x", "color": "greenish"})
            '''
        )
        run.enable()
        steve, t = run.player(), run.types
        part, Click = t.MessagePart, t.Click
        yes = part("§a§l[yes]", "§6Go", Click.RunCommand("/yes"))
        run.events.on_join(steve)
        said = run.take()
        self.assertEqual([call for call in said if call[0] == "log"], [])
        self.assertEqual([call[-1] for call in said if call[0] == "send_message"], ["§#eb7010Hi there §r§b§oyou", '{"text": 5, "x": 1}'])
        self.assertEqual([call[-1] for call in said if call[0] == "send_parts"], [
            [part("Will you? "), yes],
            [part("Will you? "), part("[rules]", None, Click.OpenUrl("https://example.org"))],
            [part("§c[no]", None, Click.RunCommand("/no")), part("§c or", None, Click.RunCommand("/no"))],
            [part("Well? "), yes, part("[write]", None, Click.SuggestCommand("/msg"))],
            [part("Hm ", "?"), part("yes")],
        ])  # fmt: skip
        self.assertEqual([call[-1] for call in said if call[0] == "broadcast"], ["one", "two", "§4all"])
        self.assertEqual(next(call for call in said if call[0] == "send_title")[2], "§5Boss")
        wand = next(call for call in said if call[0] == "give_item")[2]
        self.assertEqual((wand.name, wand.lore), ("§6Wand", ["§oold", "thing"]))
        self.assertEqual(run.command("ask", steve)[0][-1], [yes])
        self.assertEqual(run.command("say", steve)[0], ("reply", "§csaid"))
        self.assertIn("a click has the action 'change_page', and here one can run_command, suggest_command", run.command("wrong", steve)[-1][-1])
        self.assertIn("color is 'greenish', and texts have black, ", run.command("colour", steve)[-1][-1])

    def test_who_is_hidden_from_whom(self):
        steve = self.run_.player()
        self.run_.take()
        steve.hide_player()
        steve.hide_player("gems.see")
        self.assertEqual([call[2] for call in self.run_.take()], [None, self.t.Viewers.WithPermission("gems.see")])
        for other in (steve, "069a79f4-44e9-4726-a5be-fca90e38aaf5"):
            with self.assertRaisesRegex(TypeError, "hide_player hides the player it is called on"):
                steve.hide_player(other)

    def test_times_by_their_names(self):
        run = Run(
            '''
            from datetime import timedelta
            from flint_plugin import *

            def tick(*_): pass

            @every(minutes=2)
            def rarely(): pass

            @on.join
            def join(player):
                every(tick, seconds=30)
                after(timedelta(seconds=3), tick, player)
                every(tick, 20)
                for wrong in (lambda: every(second=3), lambda: every(20, tick, seconds=3), lambda: after(tick)):
                    try:
                        wrong()
                    except TypeError as error:
                        server.log(str(error))
            '''
        )
        self.assertEqual([call[1:] for call in run.enable() if call[0] == "schedule"], [(2400, 2400)])
        run.events.on_join(run.player())
        said = run.take()
        self.assertEqual([call[1:] for call in said if call[0] == "schedule"], [(600, 600), (60, 0), (20, 20)])
        self.assertEqual(
            [call[-1] for call in said if call[0] == "log"],
            [
                "every takes no second=...: what can be named there is ticks, seconds, minutes, hours, days, as in every(seconds=30)",
                "every: the time is said twice",
                "after: the time is missing: a time such as '30s', '10m' or '1h 30m' belongs there",
            ],
        )

    def test_what_a_form_has_and_what_a_command_takes_by_name(self):
        run = Run(
            '''
            from flint_plugin import *

            @command("mute", permission="staff.mute", default="op")
            def mute(player):
                player.show_form(title="Stats", body="Kills: 3", buttons=["OK"])

            @command
            def go(player):
                player.teleport(player, speed=3)

            @command
            def pig(player):
                server.spawn_entity(type="pig", at=player.location)

            @command
            def ding(player):
                server.play_sound("a.ding", player.location, viewer=player)
            '''
        )
        [spec, *_] = [call[1] for call in run.enable() if call[0] == "register_command"]
        self.assertEqual((spec.permission, spec.op_level), ("staff.mute", 2))
        [[_, _, form]] = run.command("mute", run.player())
        self.assertEqual((form.value.title, form.value.body), ("Stats", "Kills: 3"))
        self.assertIn("unexpected keyword argument 'speed': it takes entity, to", run.command("go", run.player())[0][-1])
        self.assertIn("missing 1 required positional argument: 'kind': it takes kind, at, data", run.command("pig", run.player())[0][-1])
        self.assertIn("unexpected keyword argument 'viewer': did you mean only? It takes sound, at, volume, pitch, only", run.command("ding", run.player())[0][-1])
        for options, why in (({"help": "x"}, "@command takes no help=...: what can be named there is description"), ({"default": "staff"}, "default is 'staff', not 'everyone'")):
            with self.assertRaisesRegex(TypeError, why):
                run.sdk.command("x", **options)(lambda player: None)

    def test_a_broadcast_is_for_everybody(self):
        from flint_plugin import server

        server.broadcast("hi")
        with self.assertRaisesRegex(TypeError, r"if p\.has_permission\('staff\.chat'\): p\.send_message"):
            server.broadcast("hi", "staff.chat")

    def test_the_highest_block_where_somebody_stands(self):
        from flint_plugin import server

        steve = self.run_.player()
        self.run_.take()
        server.highest_block(steve)
        server.highest_block((4, 5, 6))
        server.highest_block("overworld", 4, z=5)
        at = steve.location.block()
        self.assertEqual([call[2:] for call in self.run_.take()], [(at.x, at.z), (4, 6), (4, 5)])

    def test_a_button_of_a_question_says_what_it_does(self):
        run = Run(
            '''
            from flint_plugin import *

            told = []

            async def go(player, button):
                told.append((player.name, button))

            @command
            async def asks(player: Player):
                which = await player.ask(title="Go", buttons=["No", {"text": "Home", "on_click": go}, {"text": "Spawn", "on_click": lambda player: told.append(player.name)}])
                server.broadcast(f"{which} {told}")
                told.clear()
            @command
            async def image(player: Player):
                await player.ask("Go", [{"text": "Sword", "image": "iron_sword"}])
            @command
            def shows(player: Player):
                server.show_form(player, {"title": "Go", "buttons": [{"text": "Home", "on_click": go}]})
            @command
            async def words(player: Player):
                await player.ask("Go", [{"text": "Home", "on_click": "home"}])
            ''',
            show_form=lambda player, form: 1,
        )
        run.enable()
        steve = run.player()
        for button, said in enumerate(["0 []", f"1 {[(steve.name, 1)]}", f"2 {[steve.name]}"]):
            self.assertEqual(run.command("asks", steve)[0][2].value.buttons, ["No", "Home", "Spawn"])
            run.events.on_form_response(steve, 1, run.types.FormResponse.Button(button))
            self.assertEqual(text(run.take(), "broadcast"), said)
        for name, said in [("image", "buttons[0] has 'image', which means nothing there: did you mean picture?"), ("shows", "calls a button's on_click"), ("words", "on_click of a button has to be a function")]:
            self.assertIn(said, run.command(name, steve)[-1][-1])

    def test_what_a_player_looks_at(self):
        t, steve = self.t, self.run_.player()
        at = t.BlockPos(0, 65, 3)
        self.run_.answers |= {"eye_location": t.Location(0, 65.62, 0), "raycast": t.RayHit(t.RayTarget.Block(t.RayBlock(at, "minecraft:stone", t.Direction.NORTH)), 0, 65, 3, 3)}
        self.run_.take()
        self.assertEqual((steve.target_block().pos, steve.target_entity(20), steve.looking_at(3).distance), (at, None, 3))
        self.assertEqual([(round(call[2].z), call[3], call[4], call[5]) for call in self.run_.take() if call[0] == "raycast"], [
            (1, 5, t.RayStops.BLOCKS, steve.id), (1, 20, t.RayStops.BLOCKS | t.RayStops.ENTITIES, steve.id), (1, 3, t.RayStops.BLOCKS | t.RayStops.ENTITIES, steve.id),
        ])  # fmt: skip
        self.run_.answers["raycast"] = None
        self.assertEqual((steve.target_block(), steve.target_entity(), steve.looking_at()), (None, None, None))

    def test_what_is_usual_can_be_left_out(self):
        t = self.t
        self.assertEqual(self.sent("send_title", 1, "Hi"), [1, "Hi", "", 10, 70, 20])
        self.assertEqual(self.sent("send_title", 1, "Hi", stay=5), [1, "Hi", "", 10, 5, 20])
        self.assertEqual(self.sent("play_sound", "chime", (1, 2, 3))[2:], [1.0, 1.0, None])
        self.assertEqual(self.sent("spawn_particle", "flame", (1, 2, 3))[2:], [1, t.Vec3(0, 0, 0), 0.0, None])
        self.assertEqual(self.sent("raycast", (1, 2, 3), (0, 1, 0), 5)[3:], [t.RayStops.BLOCKS, None])
        self.assertEqual(self.sent("translate", "key"), ["key", [], "en_us"])
        self.assertEqual([self.sent("set_flight", 1, value) for value in (True, {"allowed": True, "speed": 2})], [[1, self.t.Flight(True, False, speed)] for speed in (1, 2)])
        with self.assertRaisesRegex(TypeError, r"^set_slot: slot is 'mainhand', not a whole number: 0 to 8 are"):
            self.sent("set_slot", 1, "mainhand", None)
        with self.assertRaisesRegex(TypeError, r"not a whole number.* \(schedule takes delay, period\): `after\(20, run\)`"):
            self.sent("schedule", 20, print)
        self.assertEqual(self.sent("give_item", 1, {"id": "sword", "enchantments": {"sharpness": {"level": 5}}})[1].enchantments, [t.Enchantment("sharpness", 5)])
        self.assertEqual(self.sent("give_item", 1, {"id": "sword", "enchantments": {"sharpness": 5}})[1].enchantments, [t.Enchantment("sharpness", 5)])
        # What has a slot and an item, the same way.
        shop = self.sent("show_menu", 1, {"title": "Shop", "rows": 1, "items": {0: "diamond", 8: "bread"}})[1]
        self.assertEqual(shop.items, self.sent("show_menu", 1, {"title": "Shop", "rows": 1, "items": [(0, "diamond"), (8, "bread")]})[1].items)
        self.assertEqual([(one.slot, one.item.id) for one in shop.items], [(0, "diamond"), (8, "bread")])
        self.assertEqual(self.sent("send_title", 1, "Hi", "", "0.5s", "1m")[3:], [10, 1200, 20])
        self.assertEqual(self.sent("add_effect", 1, t.Effect("speed", duration="10s"))[1].duration, 200)
        for time in ("infinite", float("inf"), -1):
            self.assertEqual(self.sent("add_effect", 1, {"id": "speed", "duration": time})[1].duration, -1)
        self.assertEqual(self.sent("show_form", 1, {"title": "Hi", "buttons": ["a"]})[1], t.Form.Buttons(t.ButtonForm("Hi", buttons=["a"])))

    def test_a_dimension_is_its_id_as_well(self):
        t, info = self.t, lambda dimension, id: SimpleNamespace(dimension=dimension, id=id)
        moon = t.Dimension.Other(3)
        self.run_.answers["dimensions"] = [info(t.Dimension.OVERWORLD, "minecraft:overworld"), info(moon, "mypack:moon")]
        self.assertEqual(self.run_.sdk._convert.dimension_named("moon"), moon)

        def placed(name):
            self.run_.take()
            self.server.block((1, 64, 3, name))
            return self.run_.take()[-1][1].dimension

        self.assertEqual([placed(name) for name in ("minecraft:the_nether", "the_end", "nether")], [t.Dimension.NETHER, t.Dimension.THE_END, t.Dimension.NETHER])
        self.assertEqual(placed("mypack:moon"), moon)
        with self.assertRaisesRegex(TypeError, "block: pos.dimension is 'mypack:sun', not one of .* or the id of a dimension there is"):
            placed("mypack:sun")
        self.assertEqual([self.run_.sdk.dimension_id(one) for one in ("nether", moon, "mypack:moon")], ["minecraft:the_nether", "mypack:moon", "mypack:moon"])

    def test_a_record_alone_says_which_case_it_is(self):
        t = self.t
        item = t.CustomItem("cake", "Cake", b"", behaviour=t.FoodSpec(2, 0.4))
        made = self.run_.sdk._types._convert.convert("CustomItem", item, "item")
        self.assertIsInstance(made.behaviour, t.ItemBehaviour)
        self.assertEqual(made.behaviour, t.ItemBehaviour.Food(made.behaviour.value))
        self.assertEqual((made.behaviour.value.nutrition, made.max_stack, made.traits), (2, 64, None))
        self.assertIs(item.behaviour.__class__, t.FoodSpec, "what the plugin has stays as it is")

    def test_what_cannot_be_meant_is_told(self):
        t = self.t
        for wrong, said in [
            (lambda: self.server.send_message("Steve", "hi"), "player is 'Steve', not a player or its id: ask server.find_player(...) for it. And send_message is for one of them: for player in server.online_players(): ... goes through all (send_message takes player, message)"),
            (lambda: self.server.send_message("@a", "hi"), "player is '@a', not a player or its id: for player in server.online_players(): ... goes through all of them"),
            (lambda: self.server.add_effect("@e[type=pig]", "speed"), "server.select('@e[type=pig]', at) says whom it means"),
            (lambda: self.server.send_message([1, 2], "hi"), "not a player or its id, and one at a time: for one in those: ..."),
            (lambda: self.server.set_block((1, 2, 3), "stone", 5), "set_block takes 2 values (pos, block), not 3"),
            (lambda: self.server.set_block((1, 2, 3), 5, facing="east"), "set_block: block is 5, not a text"),
            (lambda: self.server.play_sound(1, "chime"), "play_sound: at is 'chime', not a Location (play_sound takes sound, at, volume, pitch, only)"),
            (lambda: self.server.send_message(1 << 40, "hi"), "a whole number from -2147483648 to 2147483647"),
            (lambda: self.server.block({"x": 1}), "BlockPos needs `y`"),
            (lambda: self.server.block(None), "block: pos is None, not a BlockPos"),
            (lambda: self.server.block((1, 2, "x")), "block: pos.z is 'x', not a whole number"),
            (lambda: self.server.block((1, 2, 3, "moon")), r"block: pos.dimension is 'moon', not one of Dimension.OVERWORLD, "),
            (lambda: self.server.give_item(1, {"id": "a", "cuont": 2}), "give_item: item has 'cuont', which means nothing there"),
            (lambda: self.server.set_weather("sunny"), "set_weather: weather is 'sunny', not one of Weather.CLEAR"),
            (lambda: t.CustomItem("a", "A", b"", max_stak=3), "unexpected keyword argument 'max_stak'"),
        ]:  # fmt: skip
            with self.assertRaises(TypeError) as caught:
                wrong()
            self.assertIn(said, str(caught.exception))
            self.assertIsNone(caught.exception.__context__)
        def said(ask):
            try:
                ask()
            except Exception as error:
                return self.run_.sdk._loop.trace(error).splitlines()[0]

        steve = SimpleNamespace(id=1, name="Steve")
        self.assertEqual(said(lambda: steve.send_message("Hi")), "AttributeError: 'types.SimpleNamespace' object has no attribute 'send_message': did you mean server.send_message(player, ...)?")
        self.assertIn("server.give_item(player, ...)?", said(lambda: steve.give("diamond")))
        real = self.run_.player()
        for ask, meant in {(lambda: real.hp): "health", (lambda: real.x): "location.x", (lambda: real.is_sneaking): "sneaking", (lambda: t.ItemStack("bread").amount): "count"}.items():
            self.assertRegex(said(ask), rf"^AttributeError: .* has no attribute '\w+': did you mean {meant}\?$")
        self.assertRegex(said(lambda: (5).name), r"'int' object has no attribute 'name': that number is the id of .* server.get_entity\(id\)")
        self.assertEqual(said(lambda: broadcast("Hi")), "NameError: there is no broadcast: did you mean server.broadcast?")  # noqa: F821
        self.assertEqual(said(lambda: brodcast("Hi")), "NameError: there is no brodcast: did you mean server.broadcast?")  # noqa: F821
        self.assertEqual(said(lambda: importlib.import_module("nothing_like_it")), "ModuleNotFoundError: No module named 'nothing_like_it'")
        self.assertEqual(said(lambda: world.set_block((0, 1, 2), "stone")), "NameError: there is no world: did you mean server.set_block?")  # noqa: F821
        self.assertEqual(said(lambda: storage["a"]), "NameError: there is no storage: write `from flint_plugin import storage` at the top")  # noqa: F821
        self.assertEqual(said(lambda: self.server.give_item(1, "diamond", 5, "D")), 'TypeError: give_item takes 2 values (player, item), not 4: ItemStack("diamond", 5) is one value')
        self.assertEqual(said(lambda: self.run_.sdk._commands.command("pay", args={"to": "player"})), "TypeError: @command takes no args=...: what is typed behind /pay are the parameters of its function, such as `def pay(player, to: Player, amount: int = 1)`")
        refused = lambda: self.run_.sdk._commands.command("trust <friend:player>")(lambda player, friend: None)
        self.assertRegex(said(refused), r'^TypeError: @command\("trust <friend:player>"\): what is typed behind /trust are the parameters of its function')
        self.assertEqual(said(lambda: self.server.set_boss_bar(1, "a", "Hello", 0.5, "red")), "TypeError: set_boss_bar takes 3 values (player, id, bar), not 5: bar is one value, BossBar(title=..., progress=..., color=..., style=...)")
        self.assertEqual(said(lambda: self.server.set_time_of_day("dawn")), "TypeError: set_time_of_day: ticks is 'dawn', not a whole number (set_time_of_day takes ticks, dimension)")
        self.assertEqual(said(lambda: self.server.teleport(1, 0, 64)), "TypeError: teleport takes 2 values (entity, to), not 3: (0, 64, 0) is one value")
        self.assertIn("did you mean storage[\"visits\"] = 3", said(lambda: self.run_.sdk.storage.set("a", 1)))
        self.assertEqual(said(lambda: self.server.sendMessage(steve, "Hi")), "AttributeError: the server has no `sendMessage`: did you mean server.send_message?")
        self.assertIn('did you mean components={\'trim\': ', said(lambda: self.server.give_item(1, {"id": "stick", "trim": "gold"})))
        self.assertIn("did you mean count?", said(lambda: self.server.give_item(1, {"id": "stick", "amount": 3})))
        self.assertTrue(said(lambda: self.t.ItemStack("stick", data=5)).endswith("'data': did you mean components={'custom_data': {'door': 3}}?"))
        # What other servers call it.
        self.assertEqual(said(lambda: self.server.ban_player("Steve")), "AttributeError: the server has no `ban_player`: did you mean server.add_ban?")
        self.assertEqual(said(lambda: self.server.kick_player(steve)), "AttributeError: the server has no `kick_player`: did you mean server.kick?")
        self.assertTrue(said(lambda: self.server.mute(steve)).endswith("a `on.chat` that returns false lets them say nothing"))
        self.assertTrue(said(lambda: steve.heal()).endswith("did you mean server.set_health(entity, ...)?"))
        self.assertTrue(said(lambda: steve.getMaxHealth()).endswith("a player has it, and so has an entity: `max_health`"))
        self.assertEqual(said(lambda: Bukkit.broadcastMessage("Hi")), "NameError: there is no Bukkit: did you mean server.broadcast?")  # noqa: F821
        self.assertEqual(said(lambda: steve.nam), "AttributeError: 'types.SimpleNamespace' object has no attribute 'nam'. Did you mean: 'name'?")
        self.assertEqual(said(lambda: self.run_.sdk.after(5, 5)), "TypeError: after: what to do is missing. A function belongs there: after(20, tick)")
        with self.assertRaisesRegex(AttributeError, "did you mean server.send_message"):
            self.server.send_mesage
        with self.assertRaisesRegex(AttributeError, "Dimension has no MOON: it has OVERWORLD"):
            t.Dimension.MOON
        self.assertEqual([one for one in self.run_.take() if one not in (("dimensions",), ("storage_get", "set"))], [])

    def test_buttons_with_their_pictures(self):
        t = self.t
        self.server.show_form(3, {"title": "Shop", "buttons": ["Bread", {"text": "Sword", "picture": "iron_sword"}]})
        form = self.run_.take()[-1][2].value
        self.assertEqual((form.buttons, form.pictures), (["Bread", "Sword"], [None, t.ButtonPicture.Item("iron_sword")]))
        self.server.show_form(3, t.ButtonForm("Shop", "", [{"text": "Gem", "picture": t.ButtonPicture.Icon("gem")}]))
        self.assertEqual(self.run_.take()[-1][2].value.pictures, [t.ButtonPicture.Icon("gem")])
        wrongs = {
            "show_form: form.value has 'content', which means nothing there: did you mean body?": {"title": "Shop", "content": "Buy!", "buttons": ["Bread"]},
            "show_form: form.value.buttons[0] has 'image', which means nothing there: did you mean picture? It can have text, picture": {"title": "Shop", "buttons": [{"text": "Bread", "image": "x"}]},
        }
        for said, wrong in wrongs.items():
            with self.assertRaises(TypeError) as caught:
                self.server.show_form(3, wrong)
            self.assertIn(said, str(caught.exception))

    def test_rows_of_a_form_by_their_type(self):
        t = self.t
        rows = [{"type": "label", "text": "Hi"}, {"type": "text", "label": "Who?"}, {"type": "select", "label": "Why?", "options": ["Lag", "Spam"], "default": "Spam"}, {"type": "checkbox", "label": "Alone", "default": True}, {"type": "slider", "label": "How?", "min": 1, "max": 9}]
        self.server.show_form(3, {"title": "Hi", "fields": rows})
        fields = self.run_.take()[-1][2].value.fields
        self.assertEqual(fields, [t.FormField.Label("Hi"), t.FormField.Text(t.TextField("Who?")), t.FormField.Dropdown(t.DropdownField("Why?", ["Lag", "Spam"], 1)), t.FormField.Toggle(t.ToggleField("Alone", True)), t.FormField.Slider(t.SliderField("How?", 1, 9, 1, 1))])
        self.server.show_form(3, {"type": "confirm", "title": "Sure?"})
        self.assertEqual(self.run_.take()[-1][2], t.Form.Confirm(t.ConfirmForm("Sure?")))
        for wrong, said in ({"type": "colour", "label": "x"}, ".fields[0].type is 'colour', not one of FormField.Label(...)"), ({"type": "toggle", "label": "x", "value": True}, "has 'value', which means nothing there: did you mean initial?"):
            with self.assertRaises(TypeError) as caught:
                self.server.show_form(3, {"title": "Hi", "fields": [wrong]})
            self.assertIn(said, str(caught.exception))

    def test_colours(self):
        self.server.set_team({"name": "red", "color": "red"})
        self.server.set_boss_bar(3, "a", title="a", colour="red")
        self.server.fade_screen(3, "#ff8800", 1, 2, 3)
        team, bar, fade = self.run_.take()
        self.assertEqual((team[1].colour.name, bar[3].color.name, fade[2]), ("RED", "RED", 0xFF8800))

    def test_a_player_by_anything(self):
        uuid = "63e21151-f282-3ed8-b57c-75da3ac886a3"
        for by in (7, uuid, "Steve"):
            self.server.get_player(by)
        self.assertEqual([tuple(asked) for asked in self.run_.take()], [("get_player", 7), ("player_by_uuid", uuid), ("find_player", "Steve")])
        self.server.statistic(7, "play_time")
        self.server.statistic_of(uuid, "mined")
        self.assertEqual([tuple(asked) for asked in self.run_.take()], [("statistic", 7, "play_time", ""), ("statistic_of", uuid, "mined", "")])
        with self.assertRaisesRegex(TypeError, r"server\.statistic_of\(uuid, \.\.\.\) says it"):
            self.server.statistic(uuid, "mined")

    def test_what_an_item_does_beside_its_name(self):
        t, convert = self.t, self.run_.sdk._convert.convert
        item = convert("CustomItem", {"name": "bread", "texture": b"x", "food": {"nutrition": 2, "saturation": 1.0}}, "item")
        self.assertEqual((type(item.behaviour), item.behaviour.value.nutrition), (t.ItemBehaviour.Food, 2))
        recipe = convert("CustomRecipe", {"name": "a", "shapeless": ["bread", "stick"], "output": "bread"}, "recipe")
        self.assertEqual(recipe.input, t.RecipeInput.Shapeless(["bread", "stick"]))
        with self.assertRaisesRegex(TypeError, r"item has 'durability', which means nothing there: it can have name"):
            convert("CustomItem", {"name": "a", "texture": b"x", "durability": "much"}, "item")
        with self.assertRaisesRegex(TypeError, "item has 'held' and 'food': only one of them can be its behaviour"):
            convert("CustomItem", {"name": "a", "texture": b"x", "held": {}, "food": {}}, "item")
        # Whoever is on a team is a name or a UUID.
        self.run_.take()
        for who in (self.run_.player(), "Alex"):
            self.server.join_team(who, "red")
        self.assertEqual([call[1] for call in self.run_.take()], [self.run_.player().name, "Alex"])
        # What needs only its name can be just that.
        self.assertEqual(convert("CustomRecipe", {"name": "a", "cooking": "beef", "output": "b"}, "recipe").input.value.ingredient, "beef")
        self.assertEqual([(it.id, it.level) for it in convert("ItemStack", {"id": "bow", "enchantments": ["power", {"id": "flame", "level": 2}]}, "item").enchantments], [("power", 1), ("flame", 2)])
        self.assertEqual(convert("CustomSound", {"name": "ding", "files": b"12"}, "sound").files, [b"12"])
        fed = lambda effects: convert("CustomItem", {"name": "a", "texture": b"x", "food": {"nutrition": 1, "saturation": 1, "effects": effects}}, "item").behaviour.value.effects
        self.assertEqual([(effect.id, effect.duration, chance) for effect, chance in fed([{"id": "speed", "duration": "1s", "chance": 0.5}, ({"id": "haste", "duration": 5}, 0.25)])], [("speed", 20, 0.5), ("haste", 5, 0.25)])
        self.assertEqual([(effect.id, chance) for effect, chance in fed({"id": "luck", "duration": 9})], [("luck", 1)])
        with self.assertRaisesRegex(TypeError, r"items\[0\].texture is 'a.png', the name of a file: file\('a.png'\) is what is in it"):
            convert("Content", {"items": [{"name": "a", "texture": "a.png"}]}, "content")

    def test_things_as_most_people_write_them_down(self):
        run = Run("""
            from flint_plugin import *
            content(items={
                "ruby_sword": {"texture": "a", "attack_damage": 8, "durability": 900},
                "ruby_pickaxe": {"texture": "a", "tool": "pickaxe", "tier": "diamond", "max_durability": 1800, "damage": 4},
                "claws": {"texture": "a", "damage": 5},
                "ruby_helmet": {"texture": "a", "armor": 3, "toughness": 2},
                "ring": {"texture": "a", "slot": "chest", "armor": {"protection": 1, "look": "gold"}},
                "burger": {"texture": "a", "nutrition": 8},
                "lens": {"texture": "a", "durability": 60},
                "coke": {"texture": "a", "burn_time": 3200, "tooltip": "Hot"},
                "ruby": "emerald",
            })
            content(
                blocks={
                    "lamp": {"textures": {"top": "a", "side": "b"}, "transparent": True, "unbreakable": True, "facing": False},
                    "crate": {"texture": "a", "inventory": 18, "drops": {"item": "stick", "count": (1, 3)}},
                    "stone_too": {"texture": "a", "drops": [{"item": "stick", "count": 2}, "bread"]},
                },
                mobs={"knight": {"made_like": "zombie", "health": 100, "damage": 12, "attributes": {"scale": 2}, "equipment": {"hand": "iron_sword"}}},
                loot={"chests/simple_dungeon": [{"item": "diamond", "chance": 0.1, "count": [1, 2]}]},
                recipes={
                    "a": {"shape": ["R", "S"], "ingredients": {"R": "ruby", "S": "stick"}, "output": "stick"},
                    "b": {"type": "smelting", "input": "stone", "output": "dirt", "xp": 0.7, "time": 100},
                    "c": {"smithing": ["a", "b", "c"], "output": "d"},
                    "d": {"brewing": "awkward_potion", "reagent": "ruby", "output": "tonic"},
                    "e": {"type": "brewing", "input": "splash_potion", "ingredient": "ruby", "output": "tonic"},
                },
            )
        """)
        t, adds = run.types, run.plugin.content()
        sword, pickaxe, claws, helmet, ring, burger, lens, coke, ruby = adds.items
        self.assertEqual([one.name for one in adds.items][-1], "ruby")
        tools = [(it.behaviour.value.kind.name, it.behaviour.value.tier.name, it.behaviour.value.durability, it.behaviour.value.attack_damage) for it in (sword, pickaxe, claws)]
        self.assertEqual(tools, [("SWORD", "IRON", 900, 8), ("PICKAXE", "DIAMOND", 1800, 4), ("SWORD", "IRON", None, 5)])
        worn = [(it.behaviour.value.piece.name, it.behaviour.value.look.name, it.behaviour.value.protection, it.behaviour.value.toughness) for it in (helmet, ring)]
        self.assertEqual(worn, [("HELMET", "IRON", 3, 2), ("CHESTPLATE", "GOLD", 1, None)])
        self.assertEqual((burger.behaviour.value.nutrition, burger.behaviour.value.saturation), (8, 8))
        self.assertEqual((type(lens.behaviour), lens.behaviour.value.durability), (t.ItemBehaviour.Held, 60))
        self.assertEqual((coke.traits.burns, coke.traits.description), (3200, ["Hot"]))
        self.assertEqual((ruby.texture, ruby.behaviour), (b"emerald", t.ItemBehaviour.PLAIN))
        lamp, crate, stone = adds.blocks
        self.assertEqual((lamp.texture, lamp.top, lamp.bottom, lamp.hardness, lamp.look.name, lamp.turns.name), (b"b", b"a", None, -1, "SEE_THROUGH", "FIXED"))
        self.assertEqual((crate.holds.slots, crate.drops.value.min, crate.drops.value.max), (18, 1, 3))
        self.assertEqual([(one.min, one.max) for one in stone.drops.value], [(2, 2), (1, 1)])
        self.assertEqual((dict(adds.mobs[0].attributes), adds.mobs[0].data), ({"scale": 2, "max_health": 100, "attack_damage": 12}, '{"equipment":{"hand":"iron_sword"}}'))
        pool = adds.loot[0].edits[0].value
        self.assertEqual((pool.chance, pool.entries[0].item, pool.entries[0].max_count), (0.1, "diamond", 2))
        made = [one.input.value for one in adds.recipes]
        self.assertEqual((made[0].pattern, made[1].experience, made[1].cook_ticks, made[2].addition), (["R", "S"], 0.7, 100, "c"))
        self.assertEqual([(one.bottle, one.potion, one.reagent) for one in made[3:]], [("potion", "awkward", "ruby"), ("splash_potion", None, "ruby")])

    def test_all_that_is_wrong_is_told_at_once(self):
        with self.assertRaises(RuntimeError) as told:
            Run("""
                from flint_plugin import *
                content(
                    items={"a": {"icon": "x", "cooldown": 5}, "b": {"texture": "x", "use": lambda player: None}},
                    blocks={"c": {"texture": "x", "odd": 1, "strange": 2, "hardness": "much"}},
                )
            """)
        said = [line.partition("it can have ")[0].removeprefix("TypeError: ") for line in str(told.exception).strip("\2\3").split("\n")]
        self.assertEqual([line for line in said if line.startswith("content.")], [
            "content.items.a has 'icon', which means nothing there: did you mean texture?",
            "content.items.a has 'cooldown', which means nothing there: server.set_item_cooldown, said where it is used, has it wait",
            "content.items.b has a function 'use', and nobody calls it there: @on.interact(item='b') before a function, beside `content`, hears of it",
            "content.blocks.c has 'odd', 'strange', which mean nothing there: ",
            "content.blocks.c.hardness is 'much', not a number",
        ])
        with self.assertRaisesRegex(RuntimeError, r"content\(\) has no 'advancements': a data pack's files among the `world_files` bring them, and server.show_toast"):
            Run("from flint_plugin import *\ncontent(advancements={})")

    def test_a_thing_hears_of_itself(self):
        run = Run("""
            from flint_plugin import *
            def eat(player, item): server.broadcast(f"eaten {item.id}")
            content(
                items={"wand": {"texture": "x", "on_use": lambda player: server.broadcast(f"used by {player.name}"), "on_hit": lambda player, blow: server.broadcast("hit")}, "pie": {"texture": "x", "nutrition": 2, "on_eat": eat}},
                blocks=[{"id": "altar", "texture": "x", "on_use": lambda player, block: server.broadcast("clicked"), "on_block_break": lambda player, block: server.broadcast(f"broken {block}")}],
                mobs={"king": {"made_like": "zombie", "on_death": lambda entity, killer: server.broadcast("dead"), "on_spawn": lambda mob: server.broadcast(f"here {mob.id}")}},
            )

            @on.quit
            def quit():
                server.broadcast(f"is {server.spawn_entity('king', (1, 2, 3))}")
                server.spawn_entity("pig", (1, 2, 3))
        """, block="test:altar", spawn_entity=lambda kind, *_: 3 if kind == "king" else 4, get_entity=lambda id: run.types.Entity(id, "u", "test:king" if id == 3 else "minecraft:pig", None, 1.0, 1.0, None, None))
        t, plugin, steve = run.types, run.plugin, run.player()
        self.assertEqual([one.name for one in plugin.content().items], ["wand", "pie"])
        plugin.enable()
        run.take()
        stack = lambda id: t.ItemStack(id, 1)
        events, at = run.events, t.BlockPos(1, 2, 3)
        events.on_interact(steve, t.Hand.MAIN_HAND, stack("test:wand"), None)
        events.on_interact(steve, t.Hand.MAIN_HAND, stack("test:pie"), None)
        events.on_interact(steve, t.Hand.MAIN_HAND, None, at)
        events.on_consume(steve, stack("test:pie"))
        events.on_block_break(steve, at, "test:altar")
        events.on_block_break(steve, at, "minecraft:stone")
        events.on_quit(steve)
        self.assertEqual(text(run.take(), "broadcast").split("\n"), ["used by Steve", "clicked", "eaten test:pie", "broken test:altar", "here 3", "is 3"])
        with self.assertRaisesRegex(RuntimeError, r"content.items: there is no on_right_click of a: did you mean on_use\?\n.*there is no on_splat of a: an item can have on_use, on_hit"):
            Run("from flint_plugin import *\ncontent(items={'a': {'texture': 'x', 'on_right_click': print, 'on_splat': print}})")

    def test_whom_a_mob_follows_or_defends_can_be_said_by_themselves(self):
        run = Run(
            '''
            from flint_plugin import *
            from flint_plugin.types import FollowTask

            @on.join
            def joined(player):
                for task in ({"follow": player}, {"follow": "u"}, {"follow": {"whom": player, "near": 2}}, {"follow": EntityId(4)}, {"follow": FollowTask(player)}):
                    EntityId(5).set_task(task)
                server.set_fighter(5, {"foes": ["zombie"], "defends": player, "way": "own-way"})
            ''',
            get_player=None,
            get_entity=lambda id: run.types.Entity(id, f"z{id}", "a", None, 1.0, 1.0, None, None),
        )
        run.enable()
        steve = run.player()
        run.events.on_join(steve)
        told = [one for one in run.take() if not one[0].startswith("get_")]
        self.assertEqual([(one[2].value.whom, one[2].value.near) for one in told[:-1]], [(steve.uuid, 3), ("u", 3), (steve.uuid, 2), ("z4", 3), (steve.uuid, 3)])
        self.assertEqual((told[-1][0], told[-1][2].defends), ("set_fighter", steve.uuid))

    def test_what_lacks_its_brackets_is_told(self):
        run = Run(
            '''
            from flint_plugin import *

            @on.join
            def joined(player):
                return len(server.online_players)

            @on.quit
            def left(player):
                for item in player.inventory: pass
            '''
        )
        run.enable()
        run.events.on_join(run.player())
        run.events.on_quit(run.player())
        said = [one[2].splitlines()[0] for one in run.take() if one[0] == "log"]
        self.assertRegex(said[0], r"^on.join failed: TypeError: .*: server.online_players is a function, and what it gives is server.online_players\(\)$")
        self.assertRegex(said[1], r"^on.quit failed: TypeError: .*: player.inventory is a function, and what it gives is player.inventory\(\)$")

    def test_what_somebody_has_is_asked_of_them(self):
        run = Run(
            '''
            from flint_plugin import *

            @command
            def adds(player: Player): player.inventory().add("bread")
            @command
            def clears(player: Player):
                inv = player.inventory()
                inv.clear_all_items()
            @command
            def sets(player: Player): player.inventory.set_item(3, "bread")
            @command
            def ids(player: Player): [item.id for item in player.inventory()]
            @command
            def moves(player: Player): player.location.block().add(0, 1, 0)
            @command
            def heals(player: Player): player.health = 20
            @command
            def feeds(player: Player): player.food += 1
            @command
            def hurts(player: Player):
                boss = server.spawn_entity("pig", player)
                boss.health = 5
            @command
            def counts(player: Player):
                player.kills = 3
                server.broadcast(str(player.kills))
            @command
            def shines(player: Player): server.spawn_particle("flame", 1, 2, 3, count=5)
            ''',
            inventory=[None],
            spawn_entity=5,
        )
        run.enable()
        self.assertIn(("broadcast", "3"), [one[:2] for one in run.command("counts", run.player())])
        for name, said in {
            "adds": "'list' object has no attribute 'add': did you mean player.give_item(...)?",
            "clears": "'list' object has no attribute 'clear_all_items'",
            "sets": "has no attribute 'set_item': did you mean player.set_slot(...)?",
            "heals": "health is only what the server said, and to set it changes nothing in the game: set_health(...) does",
            "feeds": "food is only what the server said, and to set it changes nothing in the game: set_food(...) does",
            "hurts": "health is only what the server said, and to set it changes nothing in the game: set_health(...) does",
            "shines": "spawn_particle() got multiple values for argument 'count': a place is one value, such as (0, 64, 0)",
            "moves": "'BlockPos' object has no attribute 'add': did you mean offset(0, 1, 0)?",
            "ids": "'NoneType' object has no attribute 'id': an empty slot is None in that list",
        }.items():
            self.assertRegex(text(run.command(name, run.player(food=5)), "log").splitlines()[0], re.escape(said) + "$")

    def test_items_of_a_menu_that_go_by_their_slots(self):
        run = Run(
            '''
            from flint_plugin import *

            @on.join
            def joined(player):
                player.open_menu(title="Pets", rows=1, items={1: {"item": "cod", "name": "Cat", "on_click": lambda: player.kick("cat")}, 2: {"id": "bone"}, 3: "egg"})
            ''',
            show_menu=5,
        )
        run.enable()
        run.events.on_join(run.player())
        [menu] = [one[2] for one in run.take() if one[0] == "show_menu"]
        self.assertEqual([(one.slot, one.item.id, one.item.name) for one in menu.items], [(1, "cod", "Cat"), (2, "bone", None), (3, "egg", None)])
        run.events.on_menu_click(run.player(), 5, 1, run.types.MenuClick.PRIMARY)
        self.assertEqual([one[0] for one in run.take()], ["kick"])

    def test_words_of_a_command(self):
        run = Run(
            """
            from flint_plugin import *

            @command(forms=["list all", ["give", {"to": "player"}]])
            def gems(call, list=None): ...

            for wrong in ("give <to>", ["a", "[b]"]):
                try:
                    command("other", forms=wrong)(lambda call: None)
                    print("no")
                except TypeError as error:
                    print(error)
            """
        )
        *told, (_, spec) = run.enable()
        self.assertEqual([[part.name for part in form] for form in spec.forms], [["list", "all"], ["give", "to"]])
        self.assertIn("there is a < in 'give <to>'", told[0][2])

    def test_some_slots_of_many(self):
        ids = lambda: [item and item.id for item in self.run_.take()[-1][2]]  # noqa: E731
        self.server.set_inventory(3, {1: "bread", 3: {"id": "iron_helmet", "damage": 5}})
        self.assertEqual(ids(), [None, "bread", None, "iron_helmet"])
        self.server.set_inventory(3, ["bread", None])
        self.assertEqual(ids(), ["bread", None])
        self.server.set_inventory(3)
        self.assertEqual(ids(), [])
        for wrong in ("bow", {"id": "bow"}, {5000: "bow"}):
            with self.assertRaises(TypeError):
                self.server.set_inventory(3, wrong)

    def test_as_wide_each_way(self):
        self.server.spawn_particle("crit", (0, 64, 0), count=5, spread=1)
        self.assertEqual(self.run_.take()[-1][4], self.t.Vec3(1, 1, 1))
        with self.assertRaises(TypeError):
            self.server.set_velocity(3, 1)

    def test_the_games_data(self):
        sdk, steve = self.run_.sdk, SimpleNamespace(id=1, name="Steve")
        own = {"custom_data": {"door": 3, "seen": True, "none": None, "big": 3 * 10**9, "at": [1, 2.5], "name": 'a "b"\n'}, "unbreakable": {}}
        self.server.give_item(steve, {"id": "key", "components": own})
        self.assertEqual(self.run_.take()[-1][2].components, '{"custom_data":{"door":3,"seen":1b,"big":3000000000L,"at":[1,2.5],"name":"a \\"b\\"\\n"},"unbreakable":{}}')
        self.server.spawn_entity("pig", (0, 64, 0), {"NoAI": True})
        self.assertEqual(self.run_.take()[-1][3], '{"NoAI":1b}')
        data = """{NoAI:1b,Pos:[1.5d,-60.0d],"od d":'say "x"',Items:[{Slot:0b,id:"minecraft:stone"}],u:[I;1,-2],long:9223372036854775807L,e:1.0E7f, w : word , }"""
        read = {"NoAI": 1, "Pos": [1.5, -60.0], "od d": 'say "x"', "Items": [{"Slot": 0, "id": "minecraft:stone"}], "u": [1, -2], "long": 9223372036854775807, "e": 1e7, "w": "word"}
        self.assertEqual(sdk.snbt(data), read)
        self.assertEqual(sdk.snbt(r'"\u00e9\x41\s\uzzzz"'), "éA \ufffd")
        self.assertEqual(sdk.item_data(SimpleNamespace(components='{"minecraft:custom_data":{door:3}}')), {"door": 3})
        self.assertEqual([sdk.item_data(None), sdk.item_data(self.t.ItemStack("stick"))], [{}, {}])
        for wrong, said in {"{a:1": "a , or } belongs at 4", "{a}": "a : belongs at 2", "[1 2]": "a , or ] belongs at 3", '"a': 'a " belongs at 2', "{a:1}x": "nothing more belongs at 5", "": "a value belongs at 0"}.items():
            with self.assertRaises(ValueError) as caught:
                sdk.snbt(wrong)
            self.assertIn(said, str(caught.exception))

    def test_what_the_server_cannot_do_raises(self):
        why = lambda kind, message: self.t.Err(self.t.Error(getattr(self.t.ErrorKind, kind), message))
        answers = self.run_.answers
        answers["remove_world"] = why("OTHER", "no such world")
        with self.assertRaisesRegex(self.run_.sdk.ServerError, "^no such world$") as caught:
            self.server.remove_world("overworld")
        self.assertEqual((caught.exception.kind, str(caught.exception.kind)), ("other", "other"))
        # Nobody has to look first whether a player is still there.
        for call in ("send_message", "damage", "teleport", "add_score"):
            answers[call] = why("GONE", "nobody has this id")
        self.assertIs(self.server.send_message(1, "hi"), False)
        self.assertIs(self.server.damage(1, 2), False)
        self.assertIsNone(self.server.teleport(1, (0, 64, 0)))
        with self.assertRaises(self.run_.sdk.ServerError) as caught:
            self.server.add_score("Ada", "kills", 1)
        self.assertEqual(caught.exception.kind, self.t.ErrorKind.GONE)
        answers["send_message"] = why("NOT_ALLOWED", "ask the owner")
        with self.assertRaises(self.run_.sdk.ServerError) as caught:
            self.server.send_message(1, "hi")
        self.assertEqual(caught.exception.kind, "not-allowed")
        answers["send_message"] = None
        self.assertIs(self.server.send_message(1, "hi"), True)

    def test_what_came_with_0_157(self):
        steve, ada = self.run_.player(), self.run_.player("Ada", 7)
        t, last = self.t, lambda: self.run_.take()[-1]
        for only, those in ((steve, [1]), ([steve, 7], [1, 7]), (None, None)):
            self.server.play_sound("block.bell.use", steve, only=only)
            self.assertEqual(last()[-1], those)
        with self.assertRaisesRegex(TypeError, r"only\[1\] is 'Ada', not a player or its id: ask server.find_player\(...\) for it"):
            self.server.play_sound("block.bell.use", steve, only=[steve, "Ada"])
        self.run_.take()
        for seen_by, is_ in ((None, None), ("staff.vanish", t.Viewers.WithPermission("staff.vanish")), ([ada, "u"], t.Viewers.Only([ada.uuid, "u"]))):
            steve.hide_player(seen_by)
            self.assertEqual(last(), ("hide_player", 1, is_))
        steve.hide_player(only=ada)
        self.assertEqual(last(), ("hide_player", 1, t.Viewers.Only([ada.uuid])))
        steve.damage(3, kind="lava")
        self.assertEqual(last(), ("damage", 1, 3.0, None, "lava"))
        self.server.explode(steve, 3, by=ada)
        self.assertEqual(last()[-1], 7)
        self.server.set_time_of_day("noon", "the_nether")
        self.assertEqual(last(), ("set_time_of_day", 6000, t.Dimension.NETHER))
        # As it was called before.
        self.run_.answers.update(block="minecraft:stone", client="a client")
        self.assertEqual((self.server.get_block(steve), self.server.get_block is self.server.block), ("minecraft:stone", True))
        self.assertEqual((steve.get_client(), steve.client(), self.t.EntityId(1).get_client()), ("a client",) * 3)
        # Any colour.
        self.run_.take()
        steve.send_message({"text": "Hi", "color": "#FF8800", "bold": True})
        self.assertEqual(last(), ("send_message", 1, "§#ff8800§lHi"))
        self.assertEqual(self.run_.sdk.gradient("a bc", "#ff0000", "#0000ff"), "§#ff0000a §#5500aab§#0000ffc")


class Events(unittest.TestCase):
    def test_what_only_tells_stops_nothing(self):
        run = Run("""
            from flint_plugin import *

            @on.join
            def joined(player):
                return False

            @on.quit
            def left(player):
                return 5

            @on.death
            def died(player, message):
                return "cancel"
        """)
        run.enable()
        steve, heard = run.player(), run.types.Heard.HEARD
        self.assertEqual([run.events.on_join(steve), run.events.on_join(steve), run.events.on_quit(steve), run.events.on_death(steve, "x")], [heard] * 4)
        self.assertEqual(
            [said for call, *_, said in run.take() if call == "log"],
            ["on.join only tells, and what it returns stops nothing: `on.login` can keep somebody out", "on.death only tells, and what it returns stops nothing: `on.dying` can save them"],
        )

    def test_answers(self):
        run = Run("""
            from flint_plugin import *

            @on.enable
            def start():
                print("ready", end="!\\n")

            @on.block_break
            def first(player, pos, block):
                return True

            @on.block_break
            def second(player, pos, block):
                if block == "bad": raise ValueError("oh no")
                return block != "gold"

            @on.chat
            def loud(player, message):
                return ChatOutcome.Rewrite(message.upper()) if message != "?" else 5

            @on.disable
            def stop():
                print("bye")
        """)
        self.assertEqual(run.enable(), [("log", run.types.LogLevel.INFO, "ready!")])
        t, steve = run.types, run.player()
        told = lambda block: run.events.on_block_break(steve, t.BlockPos(1, 2, 3), block)
        self.assertEqual([told("stone"), told("gold")], [t.Outcome.ALLOW, t.Outcome.CANCEL])
        self.assertEqual((told("bad"), text(run.take())), (t.Outcome.ALLOW, 'on.block_break failed: ValueError: oh no\n  at plugin.py:14, in second: if block == "bad": raise ValueError("oh no")'))
        self.assertEqual(run.events.on_chat(steve, "hi"), t.ChatOutcome.Rewrite("HI"))
        self.assertEqual((run.events.on_chat(steve, "?"), text(run.take())[:60]), (t.ChatOutcome.ALLOW, "on.chat failed: TypeError: what is returned for on.chat is 5"))
        self.assertEqual(run.events.on_respawn(steve), t.Heard.UNHANDLED, "an event it has nothing for")
        self.assertEqual(text(run.disable()), "bye")

    def test_functions_take_what_they_name(self):
        run = Run("""
            from flint_plugin import *
            for code in ("", "player", "attacker, player", "p, a", "who, attacker", "p, amount, c, a, me=9", "*all", "a, b=7", "attacker, more=8, *, cause"):
                names = ", ".join(part.strip("* ").split("=")[0] for part in code.split(",") if part.strip(" *"))
                exec(f"def x({code}): server.log('info', ' '.join(map(str, [{names}])))")
                on.damage(x)
        """)
        run.enable()
        run.events.on_damage("P", 1.5, "fire", 3)
        self.assertEqual([line for _, _, line in run.take()], ["", "P", "3 P", "P 1.5", "P 3", "P 1.5 fire 3 9", "('P', 1.5, 'fire', 3)", "P 7", "3 8 fire"])

    def test_an_answer_that_need_not_wait_is_in_time(self):
        run = Run("""
            from flint_plugin import *

            @on.chat
            async def chat(player, message):
                if message == "bad": return False
                await sleep(1)
                if message == "late": return False
                return 7
        """)
        run.enable()
        allow, cancel = run.types.ChatOutcome.ALLOW, run.types.ChatOutcome.CANCEL
        self.assertEqual([run.events.on_chat(run.player(), word) for word in ("bad", "7", "late", "late")], [cancel, allow, allow, allow])
        run.take()
        for number in (1, 2, 3):
            run.events.on_timer(number)
        self.assertEqual([line[:40] for _, _, line in run.take()], ["what on.chat returned came too late: it "])

    def test_words_are_as_good_as_their_texts(self):
        run = Run("from flint_plugin import *", dimensions=[SimpleNamespace(dimension=None, id="mypack:moon")])
        t = run.types
        mode = t.GameMode.SURVIVAL
        self.assertTrue(mode == "survival" and "Survival" == mode and mode == t.GameMode.SURVIVAL and mode != "creative" and mode != t.GameMode.CREATIVE and mode != 1)
        self.assertTrue(t.Hand.MAIN_HAND == "main_hand" == t.Hand.MAIN_HAND and t.Hand.MAIN_HAND == "main-hand")
        self.assertEqual((f"{mode}", {mode: 1}["survival"], {"creative", "survival"} & {mode}), ("survival", 1, {"survival"}))
        run.enable()
        nether = t.Dimension.NETHER
        self.assertTrue(nether == "minecraft:the_nether" and nether == "the_nether" and nether == "nether" and nether != "overworld" and nether != "mypack:sun" and nether == t.Dimension.NETHER)
        self.assertEqual(f"{nether}", "minecraft:the_nether")

    def test_blocks_that_nothing_ever_is_are_told(self):
        whole = {"stone": "minecraft:stone", "minecraft:stone": "minecraft:stone", "minecraft:oak_log": "minecraft:oak_log[axis=y]"}
        run = Run("from flint_plugin import *", turned_block=lambda block, *_: whole[block])
        run.enable()
        said = [run.sdk._run._never_that("block", block) for block in whole]
        self.assertEqual(said[:2], ["block is never 'stone', but the whole id, 'minecraft:stone'", None])
        self.assertIn("such as 'minecraft:oak_log[axis=y]': block.startswith('minecraft:oak_log[') asks", said[2])

    def test_what_python_has_and_a_plugin_has_not(self):
        run = Run("""
            import asyncio, sys, threading, time
            from flint_plugin import *

            async def later():
                server.log("info", "later")

            @on.join
            def hello(player):
                asyncio.create_task(later())
                time.sleep(1)
                time.sleep(2)

            @on.quit
            def bye(player):
                asyncio.run(later())

            @on.death
            def dead(player):
                raise RuntimeError("can't start new thread")

            @on.respawn
            def back(player):
                sys.exit(1)
        """)
        run.enable()
        run.events.on_join(1)
        self.assertEqual([line[:44] for _, _, line in run.take()], ["`time.sleep` does not wait here, or the whol", "later"])
        for event, takes, why in [("quit", 1, "so there is no `asyncio.run`: "), ("death", 2, "new thread: a plugin has one thread"), ("respawn", 1, "on.respawn failed: SystemExit: 1")]:
            getattr(run.events, f"on_{event}")(*[1] * takes)
            self.assertIn(why, text(run.take()))

    def test_names_and_parameters_are_looked_at(self):
        for source, said in [
            ("@on.jion\ndef x(player): pass", "there is no event `on.jion`: did you mean join"),
            # (As other servers call them.)
            ("@on.player_leave\ndef x(player): pass", "there is no event `on.player_leave`: did you mean quit?"),
            ("@on.tick\ndef x(): pass", "there is no event `on.tick`: did you mean @every(1) before a function?"),
            ("@on.join\ndef x(player, message): pass", "`x` is for on.join, which tells it (player): it can take those of them that it needs"),
            ("@on.damage\ndef x(event): pass", "`x` is for on.damage, which tells it (player, amount, cause, attacker): it can"),
            ("@on.enable\ndef x(server): pass", "`x` is for on.enable, which tells it nothing: it cannot take anything"),
            ("content(itms=[])", "content() has no 'itms': did you mean items? It can have items, "),
            ("content(items=[CustomItem('a', 'A', b'', max_stack='many')])", "content.items[0].max_stack is 'many', not a whole number"),
            ("about(nam='x')", "about() knows no 'nam'"),
            ("@command('a b')\ndef a(call): pass\n@command('a')\ndef c(call): pass\n@command('a b')\ndef b(call): pass", "there are two commands `a b`"),
            ("@command\ndef a(call): pass\n@command('a')\ndef b(call): pass", "there are two commands `a`"),
        ]:
            with self.assertRaises(RuntimeError) as caught:
                Run("from flint_plugin import *\n" + source)
            self.assertIn(said, str(caught.exception))

    def test_an_enable_that_fails_stops_the_plugin(self):
        run = Run("from flint_plugin import *\n@on.enable\nasync def start():\n    raise ValueError('no config')")
        with self.assertRaises(Exception) as caught:
            run.enable()
        self.assertEqual(caught.exception.value, "ValueError: no config\n  at plugin.py:4, in start: raise ValueError('no config')")

    def test_content(self):
        run = Run("""
            from flint_plugin import *
            about(name="Gems", needs=["bank"])
            content(items=[CustomItem("ruby", "Ruby", "PNG")], tags={"block": {"logs": ["test:log"]}})
            content(items=[{"name": "opal_soup", "texture": b"PNG", "traits": ItemTraits(leaves="bowl", description="Hot")}])
            content(blocks=[
                CustomBlock("a", "A", b"", drops="ruby"),
                CustomBlock("b", "B", b"", drops=["ruby", BlockDrop("stick", chance=0.5)]),
                CustomBlock("c", "C", b"", drops="nothing"),
            ])
            content(enchantments=CustomEnchantment("zap", "Zap", fits="bow"))
        """)
        info, adds = run.plugin.info(), run.plugin.content()
        from flint_plugin import types as t

        self.assertEqual((info.id, info.version, info.name, [need.id for need in info.needs]), ("test", "1.0.0", "Gems", ["bank"]))
        self.assertEqual([(item.name, item.texture) for item in adds.items], [("ruby", b"PNG"), ("opal_soup", b"PNG")])
        self.assertEqual((adds.items[1].display_name, adds.items[1].traits.leaves), ("Opal Soup", t.Leftover.Item("bowl")))
        zap = adds.enchantments[0]
        self.assertEqual((zap.fits, adds.items[1].traits.description), (["bow"], ["Hot"]))
        self.assertEqual((zap.max_level, zap.weight, zap.found), (1, 5, ~t.EnchantmentFound(0)))
        ruby = t.BlockDrop("ruby")
        self.assertEqual([block.drops for block in adds.blocks], [t.BlockDrops.Items(ruby), t.BlockDrops.Several([ruby, t.BlockDrop("stick", chance=0.5)]), t.BlockDrops.NOTHING])
        self.assertEqual([(file.path, file.contents) for file in adds.world_files], [("minecraft/tags/block/logs.json", b'{"values": ["test:log"]}')])
        # Under their names, and with an id beside the name that players see.
        adds = Run("""
            from flint_plugin import *
            content(items={"ruby": {"texture": "x", "lore": "Red", "rarity": "rare", "traits": ItemTraits(burns=5)}, "wand": {"name": "Fire Wand", "texture": "x"}}, recipes={"ruby": {"input": {"shapeless": ["a"]}, "output": "ruby"}})
            content(items=[{"id": "opal", "name": "An Opal", "texture": "x"}, {"id": "jade", "texture": "x"}], enchantments={"name": "zap", "fits": "bow"})
        """).plugin.content()
        self.assertEqual([(item.name, item.display_name) for item in adds.items], [("ruby", "Ruby"), ("wand", "Fire Wand"), ("opal", "An Opal"), ("jade", "Jade")])
        self.assertEqual((adds.recipes[0].name, adds.enchantments[0].name), ("ruby", "zap"))
        traits = adds.items[0].traits
        self.assertEqual((traits.description, traits.rarity.name, traits.burns), (["Red"], "RARE", 5))
        # (What is left out of a mob is there all the same.)
        king = Run("from flint_plugin import *\ncontent(mobs={'king': {'made_like': 'zombie'}})").plugin.content().mobs[0]
        self.assertEqual((king.display_name, king.sounds.death, king.spawns), ("King", None, []))
        grounds = Run("from flint_plugin import *")
        grounds.plugin.enable()
        for ground in ("flat", "void", "normal", "minecraft:the_nether"):
            grounds.sdk.server.create_world({"name": "a", "ground": ground})
        flat, void, like, nether = (world.ground for _, world in grounds.take())
        self.assertEqual(([(layer.block, layer.height) for layer in flat.value], type(void).__name__), ([("bedrock", 1), ("dirt", 2), ("grass_block", 1)], "WorldGround_Empty"))
        self.assertEqual([str(one.value) for one in (like, nether)], ["minecraft:overworld", "minecraft:the_nether"])
        # Recipes as the game's files have them.
        first, second, *more = Run("""
            from flint_plugin import *
            content(recipes={"a": {"shape": ["R", "S"], "keys": {"R": "ruby", "S": "stick"}, "result": "wand"}})
            content(recipes=[{"name": "b", "ingredients": ["redstone", "diamond"], "result": {"id": "ruby", "count": 2}}])
            content(recipes=[{"shapeless": ["dirt"], "output": "b"}, {"ingredients": ["stick"], "result": "my:ruby"}])
        """).plugin.content().recipes
        self.assertEqual((first.input.value.pattern, first.input.value.key, first.output, first.count), (["R", "S"], [("R", "ruby"), ("S", "stick")], "wand", 1))
        self.assertEqual((second.input.value, second.output, second.count), (["redstone", "diamond"], "ruby", 2))
        self.assertEqual([one.name for one in more], ["b_2", "ruby"])
        typed = Run("""
            from flint_plugin import *
            content(recipes=[
                {"type": "minecraft:crafting_shaped", "pattern": ["#"], "key": {"#": {"item": "stick"}}, "result": {"item": "a", "count": 2}, "group": "x"},
                {"type": "shapeless", "ingredients": [{"tag": "planks"}, "stick"], "result": "a"},
                {"type": "blasting", "ingredient": "a", "result": "b", "cookingtime": 100, "experience": 0.5},
                {"smelting": "a", "output": "c", "time": "20s"},
                {"type": "smithing_transform", "base": "b", "addition": "a", "result": "d"},
                {"type": "stonecutting", "ingredient": "stone", "result": "e"},
            ])
        """).plugin.content().recipes
        shaped, shapeless, blasting, smelting, smithing, cut = (one.input.value for one in typed)
        self.assertEqual((shaped.key, typed[0].count, shapeless, smithing.base, smithing.template, cut), ([("#", "stick")], 2, ["#planks", "stick"], "b", None, "stone"))
        self.assertEqual([(one.ingredient, str(one.stations[0]), one.cook_ticks) for one in (blasting, smelting)], [("a", "blast_furnace", 200), ("a", "furnace", 400)])
        with self.assertRaisesRegex(Exception, "'crafting_special_x' is none of shaped, shapeless"):
            Run("from flint_plugin import *\ncontent(recipes=[{'type': 'crafting_special_x', 'result': 'b'}])").plugin.content()

    def test_a_menu_hears_of_its_clicks_itself(self):
        run = Run(
            """
            from flint_plugin import *

            def other(player, slot, item, menu):
                server.broadcast(f"{player.name} {slot} {item and item.id}")
                menu.close()

            @on.join
            def joins(player):
                items = [{"id": "bread", "count": 2, "on_click": lambda item: server.broadcast(f"one {item.id}")}, "apple", None, {"slot": 5, "item": "stick", "count": 3, "on_click": lambda: server.broadcast("stick")}]
                player.open_menu(title="Shop", items=items, on_click=other, on_close=lambda items, player: server.broadcast(f"{player.name} {len(items)}"))

            @on.quit
            def quits(player):
                player.open_menu({"title": "a", "on_click": lambda a, b, c, d, e, f: 0})
            """,
            show_menu=5,
        )
        run.plugin.enable()
        steve, click = run.player(), run.types.MenuClick.PRIMARY
        run.events.on_join(steve)
        ((_, _, menu),) = run.take()
        self.assertEqual((menu.rows, [(one.slot, one.item.id, one.item.count) for one in menu.items]), (1, [(0, "bread", 2), (1, "apple", 1), (5, "stick", 3)]))
        for slot in (0, 1, 5, 7):
            run.events.on_menu_click(steve, 5, slot, click)
        run.events.on_menu_close(steve, 5, [])
        self.assertEqual([asked[1] for asked in run.take() if asked[0] == "broadcast"], ["one minecraft:bread", "Steve 1 minecraft:apple", "stick", "Steve 7 None", "Steve 0"])
        run.events.on_quit(steve)
        self.assertIn("open_menu: on_click has to be a function that takes some of player, slot, click, item, menu", text(run.take(), "log"))

    def test_menus_have_the_rows_they_need(self):
        run = Run(
            """
            from flint_plugin import *

            @on.join
            def joins(player):
                for items in (["bread", {"id": "apple", "count": 2}, None, {"slot": 12, "id": "stick"}, {"slot": 20, "item": "stone"}, ItemStack("dirt")], {53: "bread"}, []):
                    server.show_menu(player, {"title": "a", "items": items})
                open_menu(player, title="a", open=[{"slot": 9, "what": "take"}])

            @on.quit
            def quits(player):
                open_menu(player, title="a", rows=2, items={4: "bread"}, open=True, stash=player.uuid)
                open_menu(player, title="a", open=[1, 12], keeping="hand-over")
            """,
            show_menu=5,
        )
        run.plugin.enable()
        run.events.on_join(run.player())
        menus = [asked[2] for asked in run.take()]
        self.assertEqual([(menu.rows, [(one.slot, one.item.id, one.item.count) for one in menu.items]) for menu in menus], [
            (3, [(0, "bread", 1), (1, "apple", 2), (12, "stick", 1), (20, "stone", 1), (5, "dirt", 1)]),
            (6, [(53, "bread", 1)]),
            (1, []),
            (2, []),
        ])
        run.events.on_quit(run.player())
        vault, sale = (asked[2] for asked in run.take())
        self.assertEqual(([one.slot for one in vault.open], vault.keeping.value), ([slot for slot in range(18) if slot != 4], run.player().uuid))
        self.assertEqual((sale.rows, [(one.slot, str(one.what), one.only, one.most) for one in sale.open]), (2, [(slot, "put_and_take", [], 0) for slot in (1, 12)]))

    def test_land_that_nobody_is_near(self):
        run = Run(
            """
            from flint_plugin import *

            @on.enable
            async def start():
                chunks = await when_loaded((20, 64, -1), (-1, 0, 3))
                server.log("info", str(len(chunks)))
                await when_loaded((0, 0, 0))
            """,
        )
        run.plugin.enable()
        ((_, chunks),) = run.take()
        self.assertEqual([(chunk.x, chunk.z) for chunk in chunks], [(-1, -1), (-1, 0), (0, -1), (0, 0), (1, -1), (1, 0)])
        self.assertEqual(run.events.on_chunks_ready(chunks), run.types.Heard.HEARD)
        self.assertEqual([(asked[0], asked[-1] if asked[0] == "log" else len(asked[1])) for asked in run.take()], [("log", "6"), ("hold_chunks", 1)])

    def test_words_behind_a_command(self):
        run = Run(
            """
            from typing import Annotated
            from flint_plugin import *

            @command("arena join")
            def join(call, name: str = "main"): return f"{call.player.name} {call.args} {name}"

            @command("arena delete", aliases=["remove"], op=True)
            def delete(call, name: str, count: Annotated[int, range(1, 9)] = 1): return f"{name} {count}"

            @command(description="Arenas")
            def arena(call, *more: str): return f"arena {more}"

            @command("arena admin info", permission="test.info")
            def info(call): "Says it"; return "told"

            @command("plain set")
            def set_it(call): return ["set", "twice"]

            @delete.complete
            def names(call): return [f"x{call.args}"]
            """,
            has_permission=False,
        )
        run.plugin.enable()
        t, V = run.types, run.types.CommandValue
        node, arena, plain = [asked[1] for asked in run.take()]
        self.assertEqual((node.node, node.description, node.default_level), ("test.info", "/arena admin info", 0))
        forms = lambda spec: [" ".join(part.name if part.takes == t.CommandTakes.WORD else f"<{part.name}>" for part in form) for form in spec.forms]
        self.assertEqual(forms(arena), ["", "<more>", "join", "join <name>", "delete <name>", "delete <name> <count>", "remove <name>", "remove <name> <count>", "admin info"])
        self.assertEqual((arena.name, arena.description, plain.name, forms(plain)), ("arena", "Arenas", "plain", ["", "set"]))
        steve, chief = run.player(), run.player("Chief", 2, op_level=2)
        self.assertEqual(run.command("arena", steve), [("reply", "arena ()")])
        self.assertEqual(run.command("arena a b", steve, more=V.Text("a b")), [("reply", "arena ('a', 'b')")])
        self.assertEqual(run.command("arena join", steve, join=V.Text("join")), [("reply", "Steve [] main")])
        self.assertEqual(run.command("arena join x", steve, join=V.Text("join"), name=V.Text("x")), [("reply", "Steve ['x'] x")])
        self.assertEqual(run.command("arena remove x 2", steve), [("refuse", "You may not use /arena delete")])
        self.assertEqual(run.command("arena remove x 2", chief, remove=V.Text("remove"), name=V.Text("x"), count=V.Whole(2)), [("reply", "x 2")])
        self.assertEqual(run.command("arena delete x", delete=V.Text("delete"), name=V.Text("x")), [("reply", "x 1")])
        self.assertEqual([asked for asked in run.command("arena admin info", steve) if asked[0] != "has_permission"], [("refuse", "You may not use /arena admin info")])
        self.assertEqual((run.command("plain"), run.answer), ([], t.Outcome.CANCEL))
        self.assertEqual(run.command("plain set"), [("reply", "set"), ("reply", "twice")])
        self.assertEqual(run.events.on_complete(t.CommandSender.CONSOLE, "arena", ["remove", "x"]), ["x['x']"])

    def test_the_tables_of_a_database_can_be_made_at_the_top(self):
        run = Run('''
            from flint_plugin import *
            db.batch("CREATE TABLE a (b)")
            db.run("INSERT INTO a VALUES (?)", "x")
            @on.enable
            def ready(): server.log(db.run("DELETE FROM a"))
        ''', db_execute=3)
        self.assertEqual([(call, text) for call, text, *_ in run.enable() if call != "log"], [("db_batch", "CREATE TABLE a (b)"), ("db_execute", "INSERT INTO a VALUES (?)"), ("db_execute", "DELETE FROM a")])
        with self.assertRaisesRegex(RuntimeError, "server.db_query was called while the plugin was being built"):
            Run('from flint_plugin import *\nrows = db.all("SELECT 1")')

    def test_settings(self):
        kept = {}
        run = Run('''
            from flint_plugin import *
            settings.toggle("welcome", True, "Greet players who join.")
            settings.whole("homes.most", 3, least=1, most=20)
            settings.number("rate", default=1.5, description="How much")
            settings.choice("mode", ["easy", "hard"])
            settings.secret("token")
            settings.time("wait", "1m 1.5s")
            settings.texts("rewards", ["say hi"])
            settings.numbers("prices", {"dirt": 0.5})
            settings.words("servers")
        ''', get_setting=lambda name: kept[name])
        t, settings = run.types, run.sdk.settings
        self.assertEqual([(s.name, s.about, s.takes, s.secret) for s in run.plugin.info().settings], [
            ("welcome", "Greet players who join.", t.SettingTakes.Toggle(True), False),
            ("homes.most", "", t.SettingTakes.Whole(t.WholeSetting(3, 1, 20)), False),
            ("rate", "How much", t.SettingTakes.Number(t.NumberSetting(1.5, None, None)), False),
            ("mode", "", t.SettingTakes.Choice(t.ChoiceSetting("easy", ["easy", "hard"])), False),
            ("token", "", t.SettingTakes.Text(""), True),
            ("wait", "", t.SettingTakes.Time(1230), False),
            ("rewards", "", t.SettingTakes.Texts(["say hi"]), False),
            ("prices", "", t.SettingTakes.Numbers([("dirt", 0.5)]), False),
            ("servers", "", t.SettingTakes.Words([]), False),
        ])
        run.enable()
        kept.update({"homes.most": t.SettingValue.Whole(3), "prices": t.SettingValue.Numbers([("dirt", 0.5)])})
        self.assertEqual((settings["homes.most"], settings["prices"], list(settings)[:2]), (3, {"dirt": 0.5}, ["welcome", "homes.most"]))
        with self.assertRaises(KeyError):
            settings["welcom"]
        run.take()
        settings["homes.most"], settings["mode"], settings["wait"], settings["servers"] = 5, "hard", "2s", {"lobby": "a:1"}
        self.assertEqual([values for _, *values in run.take()], [
            ["homes.most", t.SettingValue.Whole(5)], ["mode", t.SettingValue.Text("hard")], ["wait", t.SettingValue.Time(40)], ["servers", t.SettingValue.Words([("lobby", "a:1")])],
        ])
        with self.assertRaisesRegex(TypeError, "is 'yes', not True or False"):
            settings["welcome"] = "yes"
        for source, said in [
            ("settings.whole('a', 'x')", "'x', not a whole number"),
            ("settings.time('a', 'soon')", "the setting a is 'soon', not a time such as"),
            ("settings.text('a')\nsettings.text('a')", "there are two settings 'a'"),
            ("settings.text('a')\nprint(settings['a'])", "called while the plugin was being built"),
        ]:
            with self.assertRaises(RuntimeError) as caught:
                Run("from flint_plugin import *\n" + source)
            self.assertIn(said, str(caught.exception))

    def test_what_an_item_begins_with_stands_before_the_rest(self):
        run = Run(
            """
            from flint_plugin import *

            @command
            def gives(player: Player):
                player.give_item("bread", 3)
                player.give_item("bow", count=1, name="Old")
                player.give_item("bow", {"count": 2})
                player.set_slot(3, "stone", 5)
                player.add_effect("speed", duration="10s", amplifier=1)
                player.set_equipment(head="iron_helmet")
                server.set_equipment(7, head="stone", chest=None)
                player.add_effect("speed", "10s", 2)
                player.show_toast(title="Hi", icon="bread")
                player.show_toast("Hi", icon="bread")
                server.set_objective(name="kills", display="Kills")
                player.give_item(ItemStack("bread", 2, lore=["Old"]), name="Fresh", color="#ff0000")
                player.give_item(ItemStack("bread", 2, lore=["Old"]), 5)

            @command
            def wrong(player: Player): player.give_item("bread", cout=3)
            @command
            def wronger(player: Player): player.give_item(ItemStack("bread"), cout=3)
            @command
            def many(player: Player): player.give_item("bread", 3, "Fresh")
            @command
            def none(player: Player): player.give_item()
            @command
            def bar(player: Player): player.show_boss_bar("main")
            @command
            def mob(player: Player): player.id.set_health(5)
            """,
        )
        # (A plugin that is built has only what its code names.)
        del run.sdk._loop._tables.functions["set_boss_bar"]
        run.enable()
        given = run.command("gives", run.player())
        self.assertEqual([(asked[0], asked[-1].id, asked[-1].count, asked[-1].name) for asked in given[:4]], [("give_item", "bread", 3, None), ("give_item", "bow", 1, "Old"), ("give_item", "bow", 2, None), ("set_slot", "stone", 5, None)])
        self.assertEqual((given[4][2].id, given[4][2].duration, given[4][2].amplifier), ("speed", 200, 1))
        self.assertEqual([(asked[0], asked[2]) for asked in given[5:8]], [("set_slot", 39), ("set_equipment", run.types.EquipmentSlot.HEAD), ("set_equipment", run.types.EquipmentSlot.CHEST)])
        self.assertEqual((given[8][2].id, given[8][2].duration, given[8][2].amplifier), ("speed", 200, 2))
        self.assertEqual([(asked[0], asked[-1].title, asked[-1].icon) for asked in given[9:11]], [("show_toast", "Hi", "bread")] * 2)
        self.assertEqual((given[11][0], given[11][1].name, given[11][1].display), ("set_objective", "kills", "Kills"))
        self.assertEqual([(one.id, one.count, one.name, one.lore) for *_, one in given[12:14]], [("bread", 2, "Fresh", ["Old"]), ("bread", 5, None, ["Old"])])
        self.assertIn("dyed_color", given[12][2].components)
        for name, said in {
            "wrong": "give_item: item has 'cout', which means nothing there: did you mean count?",
            "wronger": "give_item: item has 'cout', which means nothing there: did you mean count?",
            "many": "give_item takes 2 values (player, item), not 4",
            "none": "give_item takes item as well: player, item",
            "bar": "'Player' object has no attribute 'show_boss_bar': did you mean player.set_boss_bar(...)?",
            "mob": "that number is the id of a player or another entity: did you mean server.set_health(entity, ...)?",
        }.items():
            self.assertIn(said, text(run.command(name, run.player(food=5)), "log"))

    def test_settings_by_what_they_begin_with(self):
        kept = {}
        run = Run('''
            from flint_plugin import *
            config = Settings(welcome="Hi", max_homes=3, sounds=True, rate=0.5, rewards=["a"], prices={"dirt": 1}, servers={"a": "b"})
            assert config is settings
        ''', get_setting=lambda name: kept[name])
        t, settings = run.types, run.sdk.settings
        self.assertEqual([(s.name, type(s.takes).__name__.rpartition("_")[2]) for s in run.plugin.info().settings], [
            ("welcome", "Text"), ("max_homes", "Whole"), ("sounds", "Toggle"), ("rate", "Number"), ("rewards", "Texts"), ("prices", "Numbers"), ("servers", "Words"),
        ])
        run.enable()
        kept["max_homes"] = t.SettingValue.Whole(3)
        self.assertEqual(settings.max_homes, 3)
        settings.max_homes = 5
        self.assertEqual(run.take()[-1][1:], ("max_homes", t.SettingValue.Whole(5)))
        with self.assertRaisesRegex(AttributeError, "there is no setting 'homes', only welcome, max_homes, "):
            settings.homes
        with self.assertRaisesRegex(AttributeError, r"there is no setting 'integer': did you mean settings.whole\(name, ...\)\?"):
            settings.integer("a", 1)
        with self.assertRaisesRegex(AttributeError, "there is no setting 'homes': `settings.text"):
            settings.homes = 1
        with self.assertRaises(RuntimeError) as caught:
            Run("from flint_plugin import *\nSettings(a=None)")
        self.assertIn("the setting a is None, and has to be True or False, a number", str(caught.exception))

    def test_settings_as_others_write_them(self):
        run = Run('''
            from flint_plugin import *
            Settings(
                tax={"default": 0.05, "min": 0, "max": 1, "description": "Lost on the way"}, homes={"type": int, "default": 3, "min": 1}, share={"default": 1, "max": 2.5},
                rate={"type": "float", "default": 2}, mode={"options": ["a", "b"], "default": "b"}, wait={"type": "duration", "default": "5s"}, key={"type": "password", "default": ""}, hi={"default": "Hello"},
                prices={"default": 5, "ruby": 20},
            )
        ''')
        said = {one.name: (type(one.takes).__name__.rpartition("_")[2], one.takes.value, one.about, one.secret) for one in run.plugin.info().settings}
        number = lambda value: (value.initial, value.least, value.most)
        self.assertEqual((said["tax"][0], number(said["tax"][1]), said["tax"][2]), ("Number", (0.05, 0, 1), "Lost on the way"))
        self.assertEqual([(said[name][0], number(said[name][1])) for name in ("homes", "share", "rate")], [("Whole", (3, 1, None)), ("Number", (1, None, 2.5)), ("Number", (2, None, None))])
        self.assertEqual((said["mode"][1].initial, said["mode"][1].options, said["wait"][1], said["key"][3], said["hi"][:2]), ("b", ["a", "b"], 100, True, ("Text", "Hello")))
        self.assertEqual(said["prices"][0], "Numbers")
        with self.assertRaisesRegex(RuntimeError, "the setting a does not say what it is at first"):
            Run("from flint_plugin import *\nSettings(a={'default': None, 'min': 1})")


class Commands(unittest.TestCase):
    def setUp(self):
        self.run_ = Run(
            """
            from typing import Annotated, Literal
            from flint_plugin import *

            @command(op_level=2, aliases=["prize"])
            def reward(call, who: Player, count: Annotated[int, range(1, 65)] = 1, *, reason: str = "for nothing"):
                "Gives somebody something"
                call.reply(f"{who.name} {count} {reason}")

            @command
            def light(call, how: Literal["on", "off"], really: bool = False):
                if really: raise Refuse("no!")
                call.reply(repr((how, really)))

            @command("sum")
            async def add(call, *numbers: float):
                await sleep(1)
                return str(sum(numbers))

            @command
            def go(call, warp: Annotated[str, "places"], at: Location | None = None, who: list[Player] = ()):
                call.reply(f"{warp} {at and at.x} {len(who)}")

            @command(forms=[["give", {"to": "players"}], ["give", {"to": "players"}, {"count": {"whole": (1, 9)}}], ["list"]])
            def gems(call, give=None, to=(), count=1, list=None):
                call.reply(f"{give} {len(to)} {count} {list}")

            @command
            def note(call, title, mode: Literal["a b", "c"] = "c"): return f"{title} {mode}"

            @note.complete
            def words(call): return ["on", "off", "out"]
            """,
            find_player=lambda name: self.run_.player() if name == "Steve" else None,
            online_players=lambda: [self.run_.player(), self.run_.player("Alex", 2)],
        )
        self.started = self.run_.enable()

    def test_they_are_made_of_functions(self):
        specs = [spec for what, spec in self.started if what == "register_command"]
        self.assertEqual([(s.name, s.description, s.usage, s.aliases, s.op_level) for s in specs], [
            ("reward", "Gives somebody something", "/reward <who> [count] [reason...]", ["prize"], 2),
            ("light", "", "/light <on|off> [really]", [], 0),
            ("sum", "", "/sum [numbers...]", [], 0),
            ("go", "", "/go <warp> [at] [who]", [], 0),
            ("gems", "", "", [], 0),
            ("note", "", "/note <title> [a b|c]", [], 0),
        ])  # fmt: skip

    def test_parameters_say_how_they_are_written(self):
        T, P = self.run_.types.CommandTakes, self.run_.types.CommandPart
        forms = {spec.name: spec.forms for what, spec in self.started if what == "register_command"}
        who, count = P("who", T.PLAYER), P("count", T.Whole((1, 64)))
        self.assertEqual(forms["reward"], [[who], [who, count], [who, count, P("reason", T.REST)]])
        how, really = P("how", T.Choice(["on", "off"])), P("really", T.YES_NO)
        self.assertEqual(forms["light"], [[how], [how, really]])
        self.assertEqual(forms["sum"], [[], [P("numbers", T.REST)]])
        warp, at = P("warp", T.Name("places")), P("at", T.POSITION)
        self.assertEqual(forms["go"], [[warp], [warp, at], [warp, at, P("who", T.PLAYERS)]])
        give, to = P("give", T.WORD), P("to", T.PLAYERS)
        self.assertEqual(forms["gems"], [[give, to], [give, to, P("count", T.Whole((1, 9)))], [P("list", T.WORD)]])
        title = P("title", T.TEXT)
        self.assertEqual(forms["note"], [[title], [title, P("mode", T.TEXT)]])

    def test_parts_become_parameters(self):
        run, t, V = self.run_, self.run_.types, self.run_.types.CommandValue
        steve = V.Player(run.player())
        self.assertEqual(f"{run.player()} left", f"{run.player().name} left")
        self.assertEqual(run.command("reward Steve 3 for the bridge", who=steve, count=V.Whole(3), reason=V.Text("for the bridge")), [("reply", "Steve 3 for the bridge")])
        self.assertEqual(run.command("reward Steve", who=steve), [("reply", "Steve 1 for nothing")])
        self.assertEqual(run.command("prize Steve", who=steve), [("reply", "Steve 1 for nothing")])
        self.assertEqual((run.command("light off", how=V.Text("off")), run.answer), ([("reply", "('off', False)")], t.Outcome.ALLOW))
        self.assertEqual(run.command("light on true", how=V.Text("on"), really=V.YesNo(True)), [("refuse", "no!")])
        self.assertEqual(run.command("go mine", warp=V.Text("mine")), [("reply", "mine None 0")])
        at = V.Position(t.Location(1.5, 64.0, 2.5, 0.0, 0.0))
        self.assertEqual(run.command("go mine ~ ~ ~ @a", warp=V.Text("mine"), at=at, who=V.Players([run.player()])), [("reply", "mine 1.5 1")])
        self.assertEqual(run.command("gems give @a", give=V.Text("give"), to=V.Players([run.player()])), [("reply", "give 1 1 None")])
        self.assertEqual(run.command("gems list", list=V.Text("list")), [("reply", "None 0 1 list")])
        # What the server does not read by itself is read here.
        self.assertEqual(run.command("note x \"a b\"", title=V.Text("x"), mode=V.Text("a b")), [("reply", "x a b")])
        run.command("note x y", title=V.Text("x"), mode=V.Text("y"))
        self.assertEqual(run.answer, t.Outcome.CANCEL)
        run.command("sum a", numbers=V.Text("a"))
        self.assertEqual(run.answer, t.Outcome.CANCEL)

    def test_an_answer_may_come_later(self):
        run, V = self.run_, self.run_.types.CommandValue
        self.assertEqual(run.command("sum 1 2.5", numbers=V.Text("1 2.5")), [("schedule", 1, 0)])
        run.events.on_timer(1)
        self.assertEqual(run.take(), [("log", run.types.LogLevel.INFO, "3.5")])
        run.command("sum 1", run.player(), numbers=V.Text("1"))
        run.events.on_timer(2)
        self.assertEqual(run.take(), [("send_message", 1, "1.0")])

    def test_they_are_completed(self):
        run = self.run_
        ask = lambda *words: run.events.on_complete(run.types.CommandSender.CONSOLE, words[0], list(words[1:]))
        self.assertEqual([ask("reward", ""), ask("reward", "al"), ask("reward", "Alex", "")], [["Steve", "Alex"], ["Alex"], []])
        self.assertEqual([ask("light", "o"), ask("nothing", "")], [["on", "off"], None])
        self.assertEqual([ask("note", "o"), ask("note", "x", "")], [["on", "off", "out"], ["on", "off", "out"]])

    def test_what_completes_takes_the_call_the_text_or_nothing(self):
        run = Run(
            """
            from flint_plugin import *

            @command
            def rank(player: Player, name: str): pass

            @rank.complete
            def ranks(): return ["mod", "vip"]

            @command
            def kit(player: Player, name: str): pass

            @kit.complete
            def kits(text): return [one for one in ("start", "stone", "food") if one.startswith(text)]

            @command
            def warp(player: Player, to: Player, place: str = "spawn", *why): pass

            @warp.complete("place")
            def places(who: Player, typed): return [who.name, typed + "x", "shop"]

            @warp.complete("why")
            def reasons(): return ["bored", "lost"]

            try:
                rank.complete("nam")
            except TypeError as error:
                said = str(error)

            @on.enable
            def tells(): server.broadcast(said)
            """
        )
        said = next(one[1] for one in run.enable() if one[0] == "broadcast")
        ask = lambda *words: run.events.on_complete(run.types.CommandSender.CONSOLE, words[0], list(words[1:]))
        self.assertEqual([ask("rank", ""), ask("kit", "st")], [["mod", "vip"], ["start", "stone"]])
        self.assertEqual([ask("warp", "B"), ask("warp", "Bo", ""), ask("warp", "Bo", "shop", "l"), ask("warp", "Bo", "shop", "too", "b")], [[], [], ["lost"], ["bored"]])
        steve = run.types.CommandSender.Player(run.player("Steve"))
        self.assertEqual([run.events.on_complete(steve, "warp", ["Bo", word]) for word in ("", "s")], [["Steve", "x", "shop"], ["Steve", "sx", "shop"]])
        self.assertEqual(said, '@rank.complete(\'nam\'): what is typed for /rank is name')



class Words(unittest.TestCase):
    def test_they_are_said_and_filled_in(self):
        run = Run(
            """
            from flint_plugin import *

            @word("balance", "their coins")
            def balance(player, detail):
                return 30 if player else None

            @word("richest")
            def richest(player, detail):
                '''Who has the most.'''
                return "{player}" if detail == "1" else None

            @word("broken", "")
            def broken(player, detail):
                raise ValueError("oh")

            @on.word
            def others(word, detail, about):
                return word + detail if word == "test.other" else None

            @on.chat
            def chat(player, message):
                return ChatOutcome.Rewrite(fill_in(message, player))
            """,
            fill_in=lambda text, about: text.replace("{player}", "Steve"),
        )
        steve = run.player()
        said = [(spec.name, spec.description) for name, spec in run.enable() if name == "register_word"]
        self.assertEqual(said, [("test.balance", "their coins"), ("test.richest", "Who has the most."), ("test.broken", "")])
        self.assertEqual([run.events.on_word("test.balance", "", steve), run.events.on_word("test.balance", "", None)], ["30", None])
        self.assertEqual([run.events.on_word("test.other", "1", None), run.events.on_word("test.none", "", None)], ["test.other1", None])
        filled = lambda text: run.events.on_chat(steve, text).value
        self.assertEqual(filled("{player}: {test.balance}, {{test.balance}} {test.other} {"), "Steve: 30, {30} {test.other} {")
        self.assertEqual(filled("{test.richest:1} {test.richest:2|nobody} {test.richest}."), "{player} nobody .", "no words come out of words")
        run.take()
        self.assertEqual(filled("{test.broken|?}"), "?")
        self.assertIn("the word test.broken failed", run.take()[0][2])


class Waiting(unittest.TestCase):
    def test_forms_ticks_and_who_leaves(self):
        run = Run(
            """
            import asyncio
            from flint_plugin import *

            @command
            async def ask_me(call):
                call.reply(repr(await ask(call.player, ConfirmForm("Sure?"))))
                call.reply(await ask(call.player, InputForm("Who?", [TextField("Name")])))

            @command
            async def race(call):
                async def one(n):
                    await sleep(n)
                    return n
                call.reply(await asyncio.gather(one(3), one(2)))
                try:
                    async with asyncio.timeout(0.1):
                        await asyncio.Event().wait()
                except TimeoutError:
                    call.reply("too late")

            clock = every("1s", lambda: server.broadcast("tick"))
            after(5, clock.cancel)
            """,
            show_form=lambda player, form, numbers=iter(range(1, 9)): next(numbers),
        )
        t, steve = run.types, run.player()
        self.assertEqual(run.enable()[-2:], [("schedule", 20, 20), ("schedule", 5, 0)])
        run.events.on_timer(1), run.events.on_timer(1)
        self.assertEqual(text(run.take(), "broadcast"), "tick\ntick")
        run.events.on_timer(2)
        self.assertEqual(run.take(), [("cancel_task", 1)])

        run.command("ask-me", steve)
        run.events.on_form_response(steve, 1, t.FormResponse.Confirmed(True))
        run.events.on_form_response(steve, 2, t.FormResponse.Values([t.FormValue.Text("Bob")]))
        self.assertEqual(text(run.take(), "send_message"), 'True\nBob')
        run.command("ask-me", steve)
        run.take()
        run.events.on_quit(steve)
        self.assertEqual(run.take()[0], ("send_message", 1, "None"), "whoever leaves answers no more")

    def test_commands_that_make_players_wait(self):
        kept = {}
        run = Run(
            '''
            from flint_plugin import *

            @command(cooldown="1h 30m")
            def kit(player, what: str = ""):
                if what == "no":
                    return False
                if what == "full":
                    raise Refuse("No room")
                return "Here" if what != "oh" else 1 / 0

            @command("kit vip", cooldown=100, aliases=["v"])
            async def vip(call, what: str = ""):
                return call.refuse("Not now") if what else "More"

            @on.chat
            def chat(player, message):
                return message + "!" if message == "hi" else f"[VIP] {player}: {message}"
            ''',
            storage_get=kept.get,
            storage_set=lambda key, value: kept.update({key: value}),
            storage_delete=lambda key: kept.pop(key, None),
        )
        t, steve = run.types, run.player()
        run.enable()
        run.take()
        words = lambda *all: [t.CommandGiven(name, t.CommandValue.Text(value)) for name, value in all]

        def says(*args, sender=t.CommandSender.Player(steve)):
            values = words(*([("vip", "vip")] if args[:1] == ("vip",) else []), *(("what", one) for one in args if one != "vip"))
            run.answers["command_values"] = values
            run.events.on_command(sender, "kit", list(args))
            return [asked[-1] for asked in run.take() if asked[0] in ("reply", "refuse", "log", "send_message")]

        self.assertEqual((says("no"), says("full")), ([], ["No room"]))
        self.assertIn("ZeroDivisionError", says("oh")[0])
        self.assertEqual((says(), says()), (["Here"], ["You can use /kit again in 1 h 30 min"]))
        self.assertEqual((says("vip", "x"), says("vip"), says("vip")), (["Not now"], ["More"], ["You can use /kit vip again in 5 s"]))
        self.assertEqual(says(sender=t.CommandSender.CONSOLE), ["A player is required to run this command here"])
        self.assertEqual([one.rpartition(":")[0] for one in kept], ["cooldown:kit", "cooldown:kit vip"])
        for left, said in ((200_000, "1 h 30 min"), (3600, "1 h"), (300.5, "5 min 1 s"), (41.1, "42 s")):
            kept[f"cooldown:kit:{steve.uuid}"] = str(time.time() + left)
            self.assertEqual(says(), [f"You can use /kit again in {said}"])
        self.assertEqual(run.events.on_chat(steve, "hi"), t.ChatOutcome.Rewrite("hi!"))
        self.assertEqual(run.events.on_chat(steve, "ho"), t.ChatOutcome.Format("[VIP] Steve: ho"))

    def test_what_places_are_asked(self):
        run = Run(
            '''
            import math
            from flint_plugin import *

            @on.block_break
            def broke(player, pos):
                at = player.location
                assert (at.distance((1, 64, 5)), at.distance(pos), pos.distance(player)) == (2, 0, 0)
                assert at.distance((1, 64, 5, "nether")) == math.inf and at.distance({"x": 1, "y": 60, "z": 3}) == 4
                assert at.offset(1, 0.5) == Location(2, 64.5, 3, yaw=90) and at.offset(at.direction()).block() == BlockPos(0, 64, 3)
                assert at.facing((1, 64, 9)).yaw == 0 and round(at.direction().x) == -1
                assert pos.offset(0, 1, 0).next("up").next(Direction.WEST, 3) == BlockPos(-2, 66, 3)
                assert pos.center().offset(y=1).block() == pos.next("up")
                server.set_block(pos.next("down"), "stone")
                for wrong in (lambda: at.distance("home"), lambda: pos.next("left")):
                    try:
                        wrong()
                    except (TypeError, ValueError) as error:
                        server.log("info", str(error))
            '''
        )
        run.enable()
        run.take()
        t, steve = run.types, run.player()
        steve.__dict__["location"] = t.Location(1, 64, 3, yaw=90)
        run.events.on_block_break(steve, t.BlockPos(1, 64, 3), "minecraft:stone", None)
        self.assertEqual(
            [(call, more[1]) for call, *more in run.take()],
            [("set_block", "stone"), ("log", "distance: it takes a place, such as `player.location` or `(1, 64, 3)`, and not 'home'"), ("log", "next: 'left' is none of up, down, north, south, west, east")],
        )

    def test_whoever_has_only_the_id_asks_the_same(self):
        run = Run(
            '''
            from flint_plugin import *

            @on.entity_death
            def died(entity, killer: int | None):
                boss = server.spawn_entity("zombie", (1, 2, 3))
                boss.add_effect("speed", "10s")
                boss.remove()
                boss.play_sound("block.bell.use")
                killer.give_item("bread")
                killer.play_sound("block.bell.use")
                killer.add_score("kills", 1)
                killer.clear_inventory()
                server.send_message(killer, f"{boss + 1} {type(killer) is int} {[boss]}")
                server.send_message(killer, f"{boss.id} {boss.health} {boss.kind} {boss.location.x} {killer.name} {killer.op_level} {EntityId(99).health} {[boss]}")
                server.explode(boss, 4)
                EntityId(99).play_sound("x")
            ''',
            spawn_entity=lambda *_: 12,
            get_player=lambda id: steve if id == 1 else None,
            get_entity=lambda id: zombie if id == 12 else None,
        )
        t, steve = run.types, run.player()
        zombie = t.Entity(id=12, uuid="z", kind="minecraft:zombie", location=t.Location(5, 64, 0), health=20.0, max_health=20.0, name=None, item=None)
        run.enable()
        run.events.on_entity_death(zombie, 1)
        asked = [one for one in run.take() if not one[0].startswith(("get_", "spawn_"))]
        blast = asked.pop(-2)
        self.assertEqual((asked.pop(-2)[2], blast[0], blast[1].x), ("12 20.0 minecraft:zombie 5 Steve 0 None [12]", "explode", 5))
        self.assertEqual(
            [(call, more[1].x if call == "play_sound" else more[0]) for call, *more in asked],
            [("add_effect", 12), ("remove_entity", 12), ("play_sound", 5), ("give_item", 1), ("play_sound", steve.location.x), ("add_score", "Steve"), ("set_inventory", 1), ("send_message", 1), ("log", "error")],
        )
        self.assertEqual((asked[2][-1], asked[4][-1], asked[7][2]), (None, [1], "13 False [12]"))
        self.assertTrue(all(type(one) is not t.EntityId for call in asked for one in call))
        self.assertIn("play_sound: nobody has the id 99 (any more)", asked[-1][2])

    def test_who_runs_a_command(self):
        run = Run(
            '''
            from flint_plugin import *

            @command
            def heal(player, by: int = 20):
                player.set_health(by)

            @command
            def who(player: Player | None): return player.name if player else "nobody"

            @command
            async def go(player: Player):
                if await player.ask(title="Sure?", yes="Go"): player.kick("gone")
                player.clear_inventory()
                player.open_menu(title="Shop", items=["bread"])

            @command
            def wrong(who): who.set_health(20)

            @command
            def odd(call): call.playr

            @command
            async def waits(call): await call.player.show_form(ConfirmForm("Sure?"))
            ''',
            show_form=lambda player, form: 1,
            show_menu=lambda player, menu: 1,
        )
        run.enable()
        V, steve = run.types.CommandValue, run.player()
        self.assertEqual(run.command("heal", steve), [("set_health", 1, 20)])
        self.assertEqual(run.command("heal 5", steve, by=V.Whole(5)), [("set_health", 1, 5)])
        self.assertEqual(run.command("heal"), [("refuse", "A player is required to run this command here")])
        self.assertEqual([run.command("who", steve), run.command("who")], [[("reply", "Steve")], [("reply", "nobody")]])
        self.assertEqual([asked[0] for asked in run.command("go", steve)], ["show_form"])
        run.events.on_form_response(steve, 1, run.types.FormResponse.Confirmed(True))
        self.assertEqual([asked[0] for asked in run.take()], ["kick", "set_inventory", "show_menu"])
        for name, said in {
            "wrong": "a command is given its call first, which has no `set_health`: did you mean call.player.set_health? With `player: Player` there it is given the player",
            "odd": "a command's call has no `playr`, but player, args, ",
            "waits": "'await' expression: the server answers at once, without `await`. What takes its time is `await ask(player, form)`",
        }.items():
            self.assertIn(said, text(run.command(name, steve), "log"))

    def test_the_web(self):
        run = Run(
            """
            from flint_plugin import *

            @command
            async def news(call):
                answer = await fetch("https://a.b/", method="post", body={"a": 1}, timeout=2)
                call.reply((answer.ok, answer.json(), answer.headers["x"], answer.url))
                try: await fetch("https://a.b/")
                except ConnectionError as error: call.reply(error)

            @command
            async def talk(call):
                line = await tcp.connect("a.b", 9000)
                line.send("hi\\n")
                async for words in line: server.broadcast(words)
                server.broadcast(f"{await line.read()} {line.closed} {await line.read()}")

            @command
            async def chat(call):
                socket = await websocket("wss://a.b/")
                socket.send({"a": 1})
                async for message in socket: server.broadcast(repr(message))
            """,
            http_send=lambda request, numbers=iter([7, 8]): next(numbers),
            tcp_connect=3,
            socket_open=4,
        )
        t = run.types
        run.enable()
        ((_, request),) = run.command("news")
        self.assertEqual((request.method, request.body, request.headers, request.timeout_ms), ("POST", b'{"a": 1}', [("Content-Type", "application/json")], 2000))
        run.events.on_http_response(7, t.Ok(t.HttpResponse(200, [("X", "a"), ("x", "b")], b"[1]")))
        run.events.on_http_response(8, t.Err("nobody there"))
        said = [entry[-1] for entry in run.take() if entry[0] == "log"]
        self.assertEqual(said, ['[true, [1], "a, b", "https://a.b/"]', "nobody there"])

        run.command("talk")
        run.events.on_tcp(3, t.TcpEvent.OPEN)
        self.assertEqual(run.take(), [("tcp_send", 3, b"hi\n")])
        for part in (b"one\r\ntw", b"o\nthr", b"ee"):
            run.events.on_tcp(3, t.TcpEvent.Data(part))
        self.assertEqual(text(run.take(), "broadcast"), "one\ntwo")
        run.events.on_tcp(3, t.TcpEvent.Closed("over"))
        self.assertEqual(text(run.take(), "broadcast"), "b'three' over None")

    def test_jobs(self):
        source = """
            from flint_plugin import *

            @job
            def count(n, *, step=1):
                progress(n)
                if step == 0: raise ValueError("no step")
                return list(range(0, n, step))

            @command
            async def work(call, step: int):
                try: call.reply(await count(6, step=step).heard(lambda part: call.reply(f"up to {part}")))
                except JobError as error: call.reply(error)
        """
        run, copy = Run(source, start_job=5), Run(source)
        run.enable()
        for step, said in [(2, "up to 6\n[0, 2, 4]"), (0, "up to 6\ncount: ValueError: no step\n  at plugin.py:7, in count: if step == 0: raise ValueError(\"no step\")")]:
            ((_, name, given),) = run.command(f"work {step}", step=run.types.CommandValue.Whole(step))
            end = copy.events.run_job(name, given)
            ((_, part),) = copy.take()
            run.events.on_job_progress(5, name, part)
            # (Each copy has classes of its own here.)
            end = getattr(run.types.JobEnd, type(end).__qualname__.split(".")[-1])(end.value)
            run.events.on_job_done(5, name, run.types.Ok(end.value) if "Done" in type(end).__qualname__ else run.types.Err(end.value))
            self.assertEqual(text(run.take()), said)


class Keeping(unittest.TestCase):
    def test_a_command_that_nobody_ran_is_told_of(self):
        run = Run("from flint_plugin import *\n@command\ndef heal(call): server.set_health(call.player, 20)\n@command\nasync def who(it): it.reply(it.player.name)")
        run.plugin.enable()
        for name, given, said in (("heal", "call", "entity is None, not an entity or its id"), ("who", "it", "has no attribute 'name'")):
            self.assertRegex(run.command(name, None)[-1][2], f"/{name} failed: .*{said}.* \\(no player ran /{name}: `{given}.player` is None then\\)")

    def test_a_player_is_one_thing_and_tells_how_they_are_now(self):
        run = Run(
            """
            from flint_plugin import *

            playing, wins, mobs, first = set(), {}, [], None

            @on.join
            def joined(player):
                global first
                first = first or player
                playing.add(player)
                wins[player] = wins.get(player, 0) + 1
                player.mined = getattr(player, "mined", 0)

            @on.chat
            def said(player, message):
                server.log(player is first, player in playing, wins[player], player == server.get_player(player.id), player.id == first, len(playing))

            @on.block_break
            def broke(player):
                player.mined += 1
                server.log(player.mined)

            @on.respawn
            def back(player):
                server.log(*[f"{one} {one.location.x} {one.health}" for one in sorted(playing, key=str)])

            @on.death
            def died(player):
                player.set_health(5)
                server.log(player.health)
                server.run_command("tp a 9 9 9")
                server.log(player.location.x, first.location.x)
                storage["last"] = {"who": first}

            @on.entity_death
            def gone(mob, killer):
                mobs.append(mob)
                server.log(killer == first, killer in playing, mob == mob.id, mob in {mob.id})

            @on.entity_spawn
            def came(mob):
                server.log([mob.health for mob in mobs], mob in mobs, mobs[0].id, copy(mobs[0]).health)

            from copy import copy
            """,
            get_player=lambda id: here.get(id),
            get_entity=lambda id: here.get(id),
            set_health=lambda id, health: here[id].__dict__.update(health=health),
            run_command=lambda line: here[7].__dict__.update(location=t.Location(9, 64, 0)) or [],
        )
        t, here = run.types, {}
        # (As the tests keep them: nobody whom the SDK knows.)
        at = lambda id, name, x, health=20.0: t.Player(**{**{field: None for field in t.Player.__dataclass_fields__}, "id": id, "uuid": name, "name": name, "location": t.Location(x, 64, 0), "health": health})
        pig = lambda id, health: t.Entity(id=id, uuid=f"pig{id}", kind="minecraft:pig", location=t.Location(1, 64, 0), health=health, max_health=10, name=None, item=None)

        def told(event, one, *more):
            here[one.id] = one
            getattr(run.events, f"on_{event}")(run._anew(one), *more)
            return text(run.take()).split("\n")

        run.enable()
        told("join", at(7, "a", 1))
        told("join", at(8, "b", 2))
        self.assertEqual(told("chat", at(7, "a", 3), "hi"), ["True True 1 True True 2"])
        self.assertEqual(told("chat", at(8, "b", 3), "hi"), ["False True 1 True False 2"])
        place = t.BlockPos(1, 2, 3)
        self.assertEqual([told("block_break", at(id, name, 3), place, "stone") for id, name in ((8, "b"), (8, "b"), (7, "a"))], [["1"], ["2"], ["1"]])
        # Whoever is kept is asked for again, once a turn and only if somebody wants to know.
        here[7] = at(7, "a", 50, 1.0)
        run.events.on_respawn(run._anew(at(8, "b", 61)))
        asked = run.take()
        self.assertEqual(([call for call, *_ in asked], text(asked)), (["get_player", "log"], "a 50 1.0 b 61 20.0"))
        # What the plugin does to them counts at once.
        self.assertEqual(told("death", at(8, "b", 5), "died"), ["5.0", "5 9"])
        # What is in the storage is how they were.
        here[7] = at(7, "a", 10)
        run.events.on_respawn(run._anew(at(8, "b", 61)))
        self.assertFalse([one for one in run.take() if one[0] == "storage_set"])
        # Who is gone stays as they were last, and whoever comes back is the same with another id.
        here.clear()
        self.assertEqual(told("respawn", at(8, "b", 5)), ["a 10 20.0 b 5 20.0"])
        told("join", at(12, "b", 70))
        self.assertEqual(told("chat", at(12, "b", 71), "hi"), ["False True 2 True False 2"])
        self.assertEqual(told("block_break", at(12, "b", 71), place, "stone"), ["3"])
        # Mobs as well, and whoever has only the id of somebody.
        self.assertEqual(told("entity_death", pig(3, 4.0), 7), ["True True True True"])
        self.assertEqual(told("entity_death", pig(4, 5.0), None), ["False False True True"])
        here[3] = pig(3, 2.0)
        del here[4]
        self.assertEqual(told("entity_spawn", pig(4, 7.0)), ["[2.0, 7.0] True 3 2.0"])

    def test_players_and_entities_are_asked_themselves(self):
        run = Run("from flint_plugin import *")
        run.plugin.enable()
        there = run.sdk.types.Location(0, 64, 0)
        player = run.sdk.types.Player(7, "u", "Steve", "java", there, "survival", 20, 20, 20, 3, 0, None, False)
        player.send_message("hi")
        player.run_command("spawn")
        player.set_health(player.max_health)
        mob = run.sdk.types.Entity(4, "m", "minecraft:pig", there, 10, 10, None, None)
        mob.remove()
        mob.remove_entity()
        # (What they did may have changed them.)
        self.assertEqual(run.take(), [("send_message", 7, "hi"), ("run_command_as", 7, "spawn"), ("get_player", 7), ("set_health", 7, 20), ("remove_entity", 4), ("remove_entity", 4)])
        player.play_sound("a")
        player.play_sound("b", 2, pitch=0.5)
        mob.play_sound("c")
        player.play_sound("d", (9, 0, 0), 3)
        player.play_sound((8, 0, 0), "e")
        player.play_sound("f", at=(7, 0, 0))
        mob.play_sound("g", (6, 0, 0))
        heard = [("a", 0, 1, 1, [7]), ("b", 0, 2, 0.5, [7]), ("c", 0, 1, 1, None), ("d", 9, 3, 1, [7]), ("e", 8, 1, 1, [7]), ("f", 7, 1, 1, [7]), ("g", 6, 1, 1, None)]
        self.assertEqual([(what, at.x, *rest) for _, what, at, *rest in (one for one in run.take() if one[0] == "play_sound")], heard)
        player.play_sound_as("music", "h", (5, 0, 0))
        self.assertEqual([(call, sort.name, what, at.x) for call, sort, what, at, *_ in run.take()], [("play_sound_as", "MUSIC", "h", 5)])
        for name, meant in {"heal": "did you mean player.set_health(...)?", "send_mesage": "did you mean player.send_message(...)?"}.items():
            with self.assertRaises(AttributeError) as told:
                getattr(player, name)
            self.assertIn(meant, run.sdk._loop.trace(told.exception))
        with self.assertRaises(AttributeError) as told:
            player.id.send_message
        self.assertIn("did you mean server.send_message(player, ...)?", run.sdk._loop.trace(told.exception))

    def test_all_that_a_mob_wears_at_once(self):
        run = Run("from flint_plugin import *")
        run.plugin.enable()
        run.sdk.server.set_equipment(5, {"helmet": "iron_helmet", "hand": "bow"}, 0)
        run.sdk.server.set_equipment(5, "boots", None)
        self.assertEqual([(id, slot.name, item and item.id, chance) for _, id, slot, item, chance in run.take()], [(5, "HEAD", "iron_helmet", 0), (5, "MAIN_HAND", "bow", 0), (5, "FEET", None, None)])

    def test_what_players_wear_is_in_their_slots(self):
        run = Run("from flint_plugin import *", held_slot=3, inventory=[*range(41)])
        run.plugin.enable()
        player = run.player()
        player.set_equipment({"helmet": "iron_helmet", "hand": "bow"})
        player.set_equipment("off_hand", None)
        self.assertEqual([(slot, item and item.id) for name, _, slot, item in filter(lambda asked: asked[0] == "set_slot", run.take())], [(39, "iron_helmet"), (3, "bow"), (40, None)])
        self.assertEqual(player.equipment(), [3, 40, 36, 37, 38, 39])

    def test_somebody_by_name_or_uuid(self):
        run = Run("from flint_plugin import *")
        run.plugin.enable()
        player = run.player()
        player.add_score("kills")
        player.set_operator(4)
        run.sdk.server.set_value(player, "coins", "5")
        run.sdk.server.add_ban("Eve")
        self.assertEqual([asked[:3] for asked in run.take()], [("add_score", "Steve", "kills"), ("set_operator", player.uuid, 4), ("set_value", player.uuid, "coins"), ("add_ban", "Eve", None)])
        run.sdk.server.place_template("a", (0, 64, 0))
        ((_, _, _, how),) = run.take()
        self.assertEqual((how.turn.name, how.mirror.name, how.integrity, how.entities), ("NONE", "NONE", 1, True))

    def test_a_number_and_a_text_answer_as_well(self):
        run = Run(
            '''
            from flint_plugin import *

            @on.damage
            def half(amount): return amount / 2

            @on.chat
            def quiet(message): return "cancel" if message == "x" else message.lower()

            @on.login
            def closed(): return "Closed today"

            @on.sign_change
            def lines(front): return ["a"] if front else "b"
            '''
        )
        run.enable()
        t, steve = run.types, run.player()
        self.assertEqual(run.events.on_damage(steve, 4.0, "fall", None), t.DamageOutcome.Change(2.0))
        self.assertEqual([run.events.on_chat(steve, "HI"), run.events.on_chat(steve, "x")], [t.ChatOutcome.Rewrite("hi"), t.ChatOutcome.CANCEL])
        self.assertEqual(run.events.on_login("Steve", "u", t.Edition.JAVA, None), t.LoginOutcome.Deny("Closed today"))
        self.assertEqual([run.events.on_sign_change(steve, t.BlockPos(0, 0, 0), front, []) for front in (True, False)], [t.SignOutcome.Rewrite([said]) for said in "ab"])

    def test_a_line_alone_is_told_as_info(self):
        run = Run("from flint_plugin import *")
        run.plugin.enable()
        for said in (("Ready",), ("warn", "Low"), ("Players:", 5, [1]), ("warning", 5), (run.sdk.types.LogLevel.ERROR, "x")):
            run.sdk.server.log(*said)
        self.assertEqual([(level.name, line) for _, level, line in run.take()], [("INFO", "Ready"), ("WARN", "Low"), ("INFO", "Players: 5 [1]"), ("WARN", "5"), ("ERROR", "x")])

    def test_events_of_one_thing_only(self):
        run = Run("""
            from flint_plugin import *
            @on.interact(item=["stick", "gem"])
            def use(player, item): server.log(f"used {item.id}"); return False
            @on.interact(block="chest")
            def open(player, block): server.log(f"clicked {block.x}")
            @on.block_break(item="pick", block="wheat[age=7]")
            def ripe(player, block): server.log(block)
            @on.entity_death(mob="test:king")
            def dead(entity): server.log("dead")
            @on.join()
            def hello(player): server.log("hello")
        """, block=lambda pos: "minecraft:chest[facing=north]")
        t, asks = run.types, run.events
        run.plugin.enable()

        def said(event, *args):
            return getattr(asks, f"on_{event}")(*args).name, [call[-1] for call in run.take() if call[0] == "log"]

        steve = run.player()
        self.assertEqual(said("interact", steve, t.Hand.MAIN_HAND, t.ItemStack("minecraft:stick"), None), ("CANCEL", ["used minecraft:stick"]))
        self.assertEqual(said("interact", steve, t.Hand.MAIN_HAND, t.ItemStack("test:gem"), None), ("CANCEL", ["used test:gem"]))
        self.assertEqual(said("interact", steve, t.Hand.MAIN_HAND, t.ItemStack("other:gem"), None), ("ALLOW", []))
        self.assertEqual(said("interact", steve, t.Hand.MAIN_HAND, None, t.BlockPos(4, 5, 6)), ("ALLOW", ["clicked 4"]))
        self.assertEqual(said("interact", steve, t.Hand.OFF_HAND, None, t.BlockPos(4, 5, 6)), ("ALLOW", []))
        self.assertEqual(said("block_break", steve, t.BlockPos(4, 5, 6), "minecraft:wheat[age=7]"), ("ALLOW", []))
        steve.__dict__["held_item"] = t.ItemStack("test:pick")
        self.assertEqual(said("block_break", steve, t.BlockPos(4, 5, 6), "minecraft:wheat[age=7]"), ("ALLOW", ["minecraft:wheat[age=7]"]))
        self.assertEqual(said("block_break", steve, t.BlockPos(4, 5, 6), "minecraft:wheat[age=6]"), ("ALLOW", []))
        self.assertEqual(said("join", steve), ("HEARD", ["hello"]))
        with self.assertRaisesRegex(TypeError, r'on.join\(priority=...\): there are no priorities, .*asked=.first'):
            run.sdk.on.join(priority="high")
        with self.assertRaisesRegex(TypeError, r"on.join is told of everything: only item=... can say of which"):
            run.sdk.on.join(block="stone")
        with self.assertRaisesRegex(TypeError, r"the function below: @on.interact\(item='a'\)"):
            run.sdk.on.interact(print, item="a")

    def test_a_length_of_time_and_a_text_at_the_end(self):
        run = Run('''
            from flint_plugin import *

            @command(cooldown="1m")
            def mute(call, who: Player, long: Duration, reason: str = "none"):
                return f"{who.name},{long},{reason}"

            @command
            def jail(call, long: Duration | None = None):
                return str(long)
        ''')
        t, steve = run.types, run.player()
        run.plugin.enable()
        specs = [asked[1] for asked in run.take() if asked[0] == "register_command"]
        self.assertEqual([len(spec.forms) for spec in specs], [2, 2])
        self.assertEqual([[part.takes for part in spec.forms[-1]] for spec in specs], [[t.CommandTakes.PLAYER, t.CommandTakes.TEXT, t.CommandTakes.REST], [t.CommandTakes.TEXT]])

        def says(name, **values):
            run.answers["command_values"] = [t.CommandGiven(name, t.CommandValue.Player(one) if name == "who" else t.CommandValue.Text(one)) for name, one in values.items()]
            run.events.on_command(t.CommandSender.Player(steve), name, [])
            return [asked[-1] for asked in run.take() if asked[0] in ("reply", "refuse", "log")]

        self.assertEqual(says("mute", who=steve, long="soon"), ['"soon" is not a time such as 30s, 10m, 1h30m or 7d'])
        self.assertEqual(says("mute", who=steve, long="1h30m", reason='too "loud" again'), ['Steve,108000,too "loud" again'])
        self.assertEqual([says("jail", long="7d"), says("jail")], [["12096000"], ["None"]])
        complete = lambda name, *args: run.events.on_complete(t.CommandSender.CONSOLE, name, list(args))
        self.assertEqual([complete("mute", "Steve", ""), complete("mute", "Steve", "1"), complete("jail", "1h")], [["30s", "10m", "1h", "1d", "7d"], ["1s", "1m", "1h", "1d"], ["1h"]])

    def test_what_an_item_can_have_stands_beside_its_name(self):
        run = Run('''
            from flint_plugin import *
            from flint_plugin import _loop

            @on.join
            def joins(player):
                def gives(item):
                    try:
                        player.give_item(item() if callable(item) else item)
                    except TypeError as error:
                        server.log("info", _loop.trace(error).splitlines()[0])

                gives({"id": "leather_boots", "color": "#ff0000", "unbreakable": True, "glow": False, "count": 2})
                gives(ItemStack("potion", potion="strength", max_stack_size=16, custom_model_data=7, hide_tooltip=True, unbreakable=False))
                gives({"id": "stone", "custom_data": {"a": 1}, "components": {"rarity": "epic"}})
                gives(ItemStack("stone", color=5, components=' {"minecraft:lore":[]} '))
                gives({"id": "stone", "color": 5, "components": "{}"})
                gives({"id": "player_head", "owner": "Steve", "attributes": [{"type": "armor"}], "rarity": "rare"})
                for odd in ({"color": "rouge"}, {"flags": ["HIDE_ENCHANTS"]}, {"data": 5}, {"texture": "ruby.png"}, {"attributes": {"armor": 5}}, {"colours": 1}):
                    gives({"id": "stone", **odd})
                    gives(lambda: ItemStack("stone", **odd))
        ''')
        run.enable()
        run.events.on_join(run.player())
        all = run.take()
        self.assertEqual([(asked[2].count, asked[2].components) for asked in all if asked[0] == "give_item"], [
            (2, '{"minecraft:dyed_color":16711680,"minecraft:unbreakable":{},"minecraft:enchantment_glint_override":0b}'),
            (1, '{"minecraft:potion_contents":{"potion":"strength"},"minecraft:max_stack_size":16,"minecraft:custom_model_data":{"floats":[7]},"minecraft:tooltip_display":{"hide_tooltip":1b}}'),
            (1, '{"rarity":"epic","minecraft:custom_data":{"a":1}}'),
            (1, '{"minecraft:lore":[],"minecraft:dyed_color":5}'),
            (1, '{"minecraft:dyed_color":5}'),
            (1, '{"minecraft:profile":"Steve","minecraft:attribute_modifiers":[{"type":"armor"}],"minecraft:rarity":"rare"}'),
        ])  # fmt: skip
        said = [asked[2] for asked in all if asked[0] == "log"]
        hints = ["components={'dyed_color'", "components={'tooltip_display'", "components={'custom_data'", "components={'item_model'", "components={'attribute_modifiers'", "colours"]
        self.assertEqual(len(said), 2 * len(hints), said)
        for i, line in enumerate(said):
            self.assertIn(hints[i // 2], line)

    def test_the_tags_of_a_player_and_what_only_mobs_can_keep(self):
        run = Run('''
            from flint_plugin import *

            @on.join
            def joins(player):
                server.log("info", f"{player.add_tag('red')} {player.has_tag('red')} {player.tags()} {player.remove_tag('red')}")

            @on.quit
            def quits(player):
                player.set_data("coins", 5)
        ''', add_entity_tag=True, has_entity_tag=True, entity_tags=["red"], remove_entity_tag=False)
        run.enable()
        run.events.on_join(run.player())
        self.assertEqual([asked[0] for asked in run.take()], ["add_entity_tag", "has_entity_tag", "entity_tags", "remove_entity_tag", "log"])
        run.events.on_quit(run.player())
        self.assertIn("server.set_data and server.data keep something at a block or a mob, and a table something of each player", text(run.take(), "log"))

    def test_an_open_menu_shows_something_else(self):
        run = Run(
            '''
            from flint_plugin import *

            def other(slot, item, menu):
                server.broadcast(f"{slot} {item and item.id}")
                menu.set_title("Two")

            @on.join
            def joins(player):
                global first
                first = player.open_menu(title="One", items={4: {"id": "bread", "on_click": lambda: 1 / 0}, 5: "stick"}, on_click=other)

            def again(item, menu):
                server.broadcast(f"new {item.count}")
                menu.set_item(6)

            @on.wake
            def wakes(player):
                first.set_item(4, "apple")
                first.set_item(5)
                first.set_item(6, ItemStack("stone"), count=3, on_click=again)
            ''',
            show_menu=5,
        )
        run.plugin.enable()
        steve, click = run.player(), run.types.MenuClick.PRIMARY
        run.events.on_join(steve)
        run.take()
        run.events.on_wake(steve)
        self.assertEqual([(asked[0], asked[2], asked[3] and (asked[3].id, asked[3].count)) for asked in run.take()], [("set_menu_item", 4, ("apple", 1)), ("set_menu_item", 5, None), ("set_menu_item", 6, ("stone", 3))])
        for slot in (4, 5, 6, 6):
            run.events.on_menu_click(steve, 5, slot, click)
        self.assertEqual([asked[1] if asked[0] == "broadcast" else asked[0] for asked in run.take()], ["4 minecraft:apple", "set_menu_title", "5 None", "set_menu_title", "new 3", "set_menu_item", "6 None", "set_menu_title"])
        run.events.on_menu_close(steve, 5, [])
        run.events.on_wake(steve)
        self.assertEqual(run.take(), [])

    def test_commands_that_ask_for_nothing(self):
        run = Run('''
            from flint_plugin import *

            @command
            def rules():
                return ["Be nice.", "Have fun."]

            @command(cooldown=20)
            async def late():
                return "Later"

            @command
            def restart(seconds: int = 10, why: str = ""):
                return f"{seconds} {why}"
        ''')
        run.enable()
        steve, t = run.player(), run.types
        self.assertEqual([one[-1] for one in run.command("restart", seconds=t.CommandValue.Whole(5), why=t.CommandValue.Text("news")) if one[0] == "reply"], ["5 news"])
        self.assertEqual([one[-1] for one in run.command("rules")], ["Be nice.", "Have fun."])
        self.assertEqual([one[-1] for one in run.command("late", steve) if one[0] == "reply"], ["Later"])
        with self.assertRaisesRegex(RuntimeError, r"the first parameter of a command is who runs it, and `player: str` comes after that: `def heal\(player, player: str\)`"):
            Run("from flint_plugin import *\n@command\ndef heal(player: str): pass")

    def test_the_storage_by_names(self):
        kept = {}
        run = Run("from flint_plugin import *", storage_get=kept.get, storage_set=kept.__setitem__, storage_delete=kept.pop, storage_keys=lambda prefix: [*kept])
        run.plugin.enable()
        storage = run.sdk.storage
        storage.round = 3
        storage.round += 1
        storage.wins = {}
        storage.wins["a"] = 1
        self.assertEqual((storage["round"], storage.wins, getattr(storage, "other", 7), hasattr(storage, "other")), (4, {"a": 1}, 7, False))
        del storage.round
        self.assertNotIn("round", storage)
        with self.assertRaisesRegex(TypeError, r"storage.get is a function: storage\['get'\]"):
            storage.get = 1
        with self.assertRaisesRegex(AttributeError, "storage has no `round`: it is like a dict"):
            storage.round

    def test_what_was_put_into_the_storage_and_is_changed_later(self):
        kept = {}
        run = Run(
            """
            import json
            from dataclasses import dataclass, field
            from flint_plugin import *

            wins = storage.table("wins")
            held = {}

            @dataclass
            class Arena:
                name: str
                round: int = 0
                teams: dict = field(default_factory=dict)

            def row():
                row = {"won": 0, "days": []}
                wins["a"] = row
                row["won"] += 1
                row["days"].append(3)
                return [wins["a"]["won"], len(wins["a"]["days"])]

            def log():
                log = []
                storage["log"] = log
                log.append("dirt house")
                return storage["log"]

            def hold():
                held["state"] = {"round": 1, "teams": {"red": []}, 5: "five"}
                storage["state"] = held["state"]
                held["red"] = held["state"]["teams"]["red"]

            def later():
                held["state"]["round"] += 1
                held["red"].append("Ann")
                return storage["state"]["teams"]["red"]

            def both():
                storage["state"]["round"] = 10
                storage["state"]["teams"]["red"] += ["Bob"]
                held["state"]["round"] += 1
                del storage["state"][5]
                return [storage["state"]["round"], held["red"], len(held["state"])]

            def twice():
                one = {"n": 1}
                wins["b"] = {"one": one, "two": one, "all": (one, one)}
                one["n"] = 2
                return wins["b"]

            def again():
                for n in range(50):
                    storage["state"] = held["state"]
                    wins["again"] = {"red": held["red"]}
                    held["state"]["round"] = n
                return storage["state"]["round"]

            def gone():
                del storage["state"]
                held["state"]["round"] = 30
                return "state" in storage

            def odd():
                row = {}
                wins["c"] = row
                row["seen"] = {1, 2}

            def arena():
                held["arena"] = wins["arena"] = Arena("lava")
                held["arena"].round = 3

            def goes_on():
                held["arena"].teams["red"] = [1]
                wins["arena"]["round"] += 1
                return held["arena"].round

            def many():
                held["all"] = [{"n": 0} for _ in range(300)]
                for n, one in enumerate(held["all"]):
                    wins[f"m{n}"] = one

            def all():
                for one in held["all"]:
                    one["n"] = 7

            def nobody():
                held.clear()

            @command
            def t(player, step: str):
                return json.dumps(globals()[step]())
            """,
            storage_get=kept.get,
            storage_set=kept.__setitem__,
            storage_delete=lambda key: kept.pop(key, None),
            storage_keys=lambda prefix: sorted(key for key in kept if key.startswith(prefix)),
        )
        run.enable()

        def does(step):
            asked = run.command(f"t {step}", run.player(), step=run.types.CommandValue.Text(step))
            said = [one[-1] for one in asked if one[0] in ("reply", "refuse", "log")]
            return json.loads(said[0]) if said and len(said) == 1 and "\n" not in said[0] else said

        def now(key):
            return json.loads(kept.get(key, "null"))

        self.assertEqual((does("row"), now("wins/a")), ([1, 1], {"won": 1, "days": [3]}))
        self.assertEqual((does("log"), now("log")), (["dirt house"], ["dirt house"]))
        does("hold")
        # (Somebody still has it when the next event comes.)
        self.assertEqual((does("later"), now("state")), (["Ann"], {"round": 2, "teams": {"red": ["Ann"]}, "5": "five"}))
        self.assertEqual((does("both"), now("state")), ([11, ["Ann", "Bob"], 2], {"round": 11, "teams": {"red": ["Ann", "Bob"]}}))
        self.assertEqual((does("twice"), now("wins/b")), ({"one": {"n": 2}, "two": {"n": 2}, "all": [{"n": 2}, {"n": 2}]},) * 2)
        self.assertEqual((does("again"), now("state")["round"]), (49, 49))
        self.assertLess(len(run.sdk._keep._held), 12)
        self.assertEqual((does("gone"), now("state")), (False, None))
        self.assertRegex(str(does("odd")), "storage keeps numbers, texts, lists")
        self.assertEqual((does("log"), now("wins/c")), (["dirt house"], {}))
        does("arena")
        self.assertEqual((now("wins/arena")["round"], does("goes_on"), now("wins/arena")), (3, 4, {"name": "lava", "round": 4, "teams": {"red": [1]}}))
        # What many hold is looked at bit by bit, and all of it at the end.
        does("many")
        does("all")
        self.assertIn(0, [now(f"wins/m{n}")["n"] for n in range(300)])
        run.disable()
        self.assertEqual({now(f"wins/m{n}")["n"] for n in range(300)}, {7})
        does("nobody")
        for _ in range(100):
            does("log")
        self.assertEqual((run.sdk._keep._held, run.sdk._keep._new, run.sdk._keep._copies), ({}, {}, {}))

    def test_tables_that_keep_themselves(self):
        kept = {}

        def start():
            run = Run(
                """
                import json
                from flint_plugin import *

                coins = storage.table("coins", 0)
                homes = storage.table("homes", {"list": [], "made": 1})
                regions = storage.table("regions")
                old = []
                steps = {}
                step = lambda run: steps.setdefault(run.__name__, run)

                @step
                def first(player):
                    return ["spawn" in regions, player in homes, homes[player].made, len(homes), coins[player], regions.get("spawn")]

                @step
                def pay(player):
                    coins[player] += 5
                    return coins[player.uuid]

                @step
                def home(player):
                    mine = homes[player]
                    mine.list.append({"name": "cave", "at": player.location})
                    mine.last = mine["list"][0]
                    mine.list[0].name = "mine"
                    mine.list += [3, 1]
                    mine.list[1:] = sorted(mine.list[1:])
                    mine[5] = (1, None)
                    return mine.list[0] is homes[player]["list"][0]

                @step
                def far(player):
                    mine = homes[player]
                    at = mine.list[0].at
                    return [at.distance(player.location), at.offset(0, 1, 0).y, at.block().y, mine.list[0].name, mine.last.name, mine.list[1:], mine[5], 5 in mine]

                @step
                def region(player):
                    regions["the spawn"] = {"min": player.location.block(), "flags": {}}
                    region = regions["the spawn"]
                    region.flags.pvp = True
                    regions["the spawn"] = region
                    region.flags |= {"build": False}
                    old.append(region)

                @step
                def everything(player):
                    return [dict(regions), {**coins}, list(regions), repr(regions), json.dumps(regions["the spawn"])]

                @step
                def clear(player):
                    mine = homes[player]
                    mine.list = [one for one in mine.list if one == 1]
                    del mine.last, mine[5]
                    mine.pop("made")
                    del regions["the spawn"]
                    old[0].flags.pvp = False
                    return ["the spawn" in regions, regions.pop("the spawn", None), len(regions), mine.pop("nothing", 7)]

                @step
                def odd(player):
                    import copy, pickle
                    mine = homes[player]
                    mine.list.extend([3, 2, 4])
                    mine.list.sort(reverse=True)
                    mine.list.remove(3)
                    mine.setdefault("more", {}).setdefault("deep", [1]).insert(0, 0)
                    for one in (pickle.loads(pickle.dumps(mine)), copy.deepcopy(mine)):
                        one.list.append(9)
                    return [type(one).__name__, type(one.list).__name__, one.more.deep]

                for name, bad in dict(nan=float("nan"), a_set={1}, many="x" * 400).items():
                    steps[name] = lambda player, bad=bad: homes[player].update(bad=[bad])
                steps["none"] = lambda player: regions["nothing"]
                steps["dot"] = lambda player: regions.nothing
                steps["key"] = lambda player: regions[1.5]

                @command
                def t(player, step: str):
                    return json.dumps(steps[step](player))
                """,
                storage_get=kept.get,
                storage_set=keep,
                storage_delete=lambda key: kept.pop(key, None),
                storage_keys=lambda prefix: sorted(key for key in kept if key.startswith(prefix)),
            )
            run.enable()
            return run

        def keep(key, value):
            if len(value) > 400:
                raise run.sdk.ServerError("the storage is full")
            kept[key] = value

        def does(step):
            asked = run.command(f"t {step}", run.player(), step=run.types.CommandValue.Text(step))
            said = [one[-1] for one in asked if one[0] in ("reply", "refuse", "log")]
            try:
                said = json.loads(said[0])
            except ValueError:
                pass
            return said, [one[1] for one in asked if one[0] == "storage_set"]

        run = start()
        self.assertEqual((does("first"), kept), (([False, False, 1, 0, 0, None], []), {}))
        self.assertEqual((does("pay")[0], does("pay"), kept), (5, (10, ["coins/00000001-0000"]), {"coins/00000001-0000": "10"}))
        # However much was changed, it is kept once.
        self.assertEqual((does("home"), does("region")), ((True, ["homes/00000001-0000"]), (None, ["regions/the spawn"])))
        run = start()
        self.assertEqual(does("far")[0], [0, 65, 64, "mine", "cave", [1, 3], [1, None], True])
        spawn = {"min": {"dimension": "minecraft:overworld", "x": 0, "y": 64, "z": -4}, "flags": {"pvp": True, "build": False}}
        self.assertEqual(does("everything")[0], [{"the spawn": spawn}, {"00000001-0000": 10}, ["the spawn"], repr({"the spawn": spawn}), json.dumps(spawn)])
        does("region")
        self.assertEqual((does("clear")[0], kept["homes/00000001-0000"]), ([False, None, 0, 7], '{"list":[1]}'))
        self.assertEqual((does("odd")[0], kept["homes/00000001-0000"]), (["Kept", "list", [0, 1]], '{"list":[4,2,1],"more":{"deep":[0,1]}}'))
        for step, said in dict(nan="cannot be nan, which is no number", a_set="storage keeps numbers", none="KeyError", dot=r"a row of it is `regions\['nothing'\]`", key="or players for names").items():
            self.assertRegex(does(step)[0][0], said)
        asked = run.command("t many", run.player(), step=run.types.CommandValue.Text("many"))
        self.assertRegex(text(asked), r"keeping homes\['00000001-0000'\].*the storage is full")

    def test_what_is_kept_can_stand_at_the_top(self):
        kept = {"lots": '[{"price":5}]', "wins": '{"a":1}', "other": '"text"'}
        run = Run(
            """
from flint_plugin import *
lots = storage.setdefault("lots", [])
wins = storage.setdefault("wins", {"z": 1})
homes = storage.setdefault("homes", {"first": {}})
homes["first"]["x"] = 1
other = storage.setdefault("other", [])

@on.enable
def enable():
    lots[0]["price"] += 1
    lots.append({"price": 7})
    wins["b"] = 2
    homes["second"] = 2

@command
def says(call):
    wins["c"] = wins is storage["wins"]
    server.broadcast(repr([lots, storage["wins"], homes, other, storage["other"]]))
""",
            storage_get=kept.get, storage_set=kept.__setitem__, storage_delete=kept.pop, storage_keys=lambda prefix: [k for k in kept if k.startswith(prefix)],
        )  # fmt: skip
        self.assertEqual(len(kept), 3)
        run.enable()
        said = next(asked[1] for asked in run.command("says", run.player()) if asked[0] == "broadcast")
        self.assertEqual(said, repr([[{"price": 6}, {"price": 7}], {"a": 1, "b": 2, "c": True}, {"first": {"x": 1}, "second": 2}, [], "text"]))
        self.assertEqual(kept, {"lots": '[{"price":6},{"price":7}]', "wins": '{"a":1,"b":2,"c":true}', "other": '"text"', "homes": '{"first":{"x":1},"second":2}'})
        for code in ('storage.get("lots", [])', 'storage["lots"]', 'storage.setdefault("n", 0)'):
            with self.assertRaisesRegex(RuntimeError, "storage_get was called while the plugin was being built.*At the top can stand `homes = storage.setdefault"):
                Run(f"from flint_plugin import *\nx = {code}")

    def test_storage_and_the_database(self):
        kept = {}
        run = Run(
            "from flint_plugin import *",
            storage_get=kept.get, storage_set=kept.__setitem__, storage_delete=kept.pop, storage_keys=lambda prefix: [k for k in kept if k.startswith(prefix)],
        )  # fmt: skip
        run.enable()
        storage, db, t = run.sdk.storage, run.sdk.db, run.types
        storage["a"] = {"b": [1, None]}
        storage.setdefault("n", 5)
        self.assertEqual((kept, storage["a"], storage.get("c", 3), "n" in storage, len(storage), sorted(storage)), ({"a": '{"b":[1,null]}', "n": "5"}, {"b": [1, None]}, 3, True, 2, ["a", "n"]))
        # (What is changed in it is kept, as in a table.)
        row = storage["a"]
        row["b"].append(2)
        storage.setdefault("wins", {})[run.player()] = 1
        run.sdk._loop.loop.run_ready()  # (As at the end of every event.)
        self.assertEqual(kept, {"a": '{"b":[1,null,2]}', "n": "5", "wins": '{"00000001-0000":1}'})
        storage["a"] = row
        row.c = 1
        storage["wins"] = {}
        run.sdk._loop.loop.run_ready()
        self.assertEqual((kept.pop("wins"), kept["a"], storage["a"] is row), ("{}", '{"b":[1,null,2],"c":1}', True))
        storage["a"] = {}
        row.d = 1
        run.sdk._loop.loop.run_ready()
        self.assertEqual((kept["a"], storage["a"]), ("{}", {}))
        del storage["a"]
        self.assertRaises(KeyError, lambda: storage["a"])
        # Places and items, as they are.
        steve = run.player()
        storage["homes"] = {"mine": steve.location, "all": [t.ItemStack("bread", 2), t.GameMode.CREATIVE, t.Dimension.NETHER, t.DbValue.Integer(5), t.DbValue.NULL]}
        kept_home, (bread, *rest) = storage["homes"]["mine"], storage["homes"].all
        self.assertEqual((kept_home.x, kept_home["dimension"], bread.id, bread.count, rest), (0.5, "minecraft:overworld", "bread", 2, ["creative", "minecraft:the_nether", {"integer": 5}, "null"]))
        run.sdk.server.teleport(steve, kept_home)
        self.assertEqual(run.take()[-1][2], steve.location)
        run.sdk.server.give_item(steve, bread)
        self.assertRaisesRegex(AttributeError, "there is no w: it has", lambda: kept_home.w)
        self.assertRaisesRegex(TypeError, "storage keeps numbers", lambda: storage.update(a={1, 2}))
        run.take()
        run.answers["db_query"] = t.DbRows(["name", "points"], [[t.DbValue.Text("Steve"), t.DbValue.Integer(3)], [t.DbValue.NULL, t.DbValue.Real(0.5)]])
        self.assertEqual(db.all("SELECT", 1, "x", None, 2.5, b"y"), [{"name": "Steve", "points": 3}, {"name": None, "points": 0.5}])
        self.assertEqual(run.take(), [("db_query", "SELECT", [t.DbValue.Integer(1), t.DbValue.Text("x"), t.DbValue.NULL, t.DbValue.Real(2.5), t.DbValue.Blob(b"y")])])
        self.assertEqual(db.get("SELECT")["name"], "Steve")
        # As Python's own sqlite3 has it.
        self.assertEqual((db.get("SELECT")[0], db.get("SELECT")[-1]), ("Steve", 3))
        run.take()
        sent = lambda *values: (db.all(*values), run.take()[0][2])[1]
        one, two = t.DbValue.Integer(1), t.DbValue.Integer(2)
        self.assertEqual([sent("? ?", (1, 2)), sent("? ?", [1, 2]), sent("SELECT ':c' WHERE a = :b AND b = :a OR c = :b", {"a": 1, "b": 2})], [[one, two], [one, two], [two, one]])
        for values, said in [((("a", 1), 2), "json.dumps"), (({"b": 1},), "the statement asks for :a, and there is only b")]:
            with self.assertRaisesRegex(TypeError, said):
                db.all("SELECT :a", *values)
        with self.assertRaisesRegex(KeyError, "coins: the row has name, points"):
            db.get("SELECT")["coins"]


class Land(unittest.TestCase):
    """The same as the tests of the Rust SDK (src/land.rs and src/area.rs)."""

    def setUp(self):
        self.run_ = Run("from flint_plugin import *\n@land\ndef hills(chunk):\n    chunk.set(chunk.x * 16, 5, chunk.z * 16, 'stone')\n    if chunk.x > 5: raise ValueError('too far')")
        self.sdk = self.run_.sdk

    def wanted(self, x, z, land="hills"):
        return self.run_.types.WantedChunk("a:b", land, 7, x, z, -64, 384)

    def test_blocks_go_where_they_belong(self):
        c = self.sdk.LandChunk(self.wanted(-1, 2))
        c.set(-1, -64, 32, "stone")
        for x, y in ((0, -64), (-1, -65), (-16, 400)):
            c.set(x, y, 32, "gold_block")
        self.assertEqual((c.get(-1, -64, 32), c.get(-2, -64, 32), c.get(0, -64, 32)), ("stone", "minecraft:air", None))
        c.fill(-16, 47, float("-inf"), -61, "dirt")
        c.fill(-16, 47, -60, -60, "grass_block")
        self.assertEqual((c.top(-16, 47), c.top(-1, 32), c.top(-5, 40), c.top(5, 40)), (-60, -64, None, None))
        c.fill_box((-3, 10, 60), (30, 8, 46), "bricks")
        self.assertEqual(sum(c.top(x, z) == 10 for x, z in c.columns()), 3 * 2)
        for y, z in ((9, 46), (9, 48), (300, 46)):
            c.contents(-3, y, z, "{a:1}")
        m = c.made()
        self.assertEqual(m.palette, ["minecraft:air", "stone", "gold_block", "dirt", "grass_block", "bricks"])
        self.assertEqual((len(m.blocks), m.blocks[15], m.contents, m.biomes, m.dressed), ((10 + 64 + 1) * 256, 1, [((9 + 64) * 256 + 14 * 16 + 13, "{a:1}")], b"", False))

    def test_biomes(self):
        c = self.sdk.LandChunk(self.wanted(0, 0))
        c.biome(5, 15, 2)
        c.biome(16, 0, 3)
        self.assertEqual(list(c.made().biomes), [0] * 13 + [2, 0, 0])
        c.biome_at(0, -57, 0, 1)
        b = c.made().biomes
        self.assertEqual((len(b), b[16], b[0], b[13], b[95 * 16 + 13]), (96 * 16, 1, 0, 2, 2))
        c.biome(0, 0, 4)
        b = c.made().biomes
        self.assertEqual((b[0], b[16], b[95 * 16]), (4, 4, 4))

    def test_the_same_numbers_as_in_rust(self):
        self.assertEqual(f"{self.sdk.Noise(1 << 40 | 99, 3).at3(1.25, -7.5, 1000.125):.12f}", "-0.156054760729")
        self.assertEqual(self.sdk.Noise(3, 1).at3(4.0, -2.0, 9.0), 0.0)
        # What the noise remembers of other places makes no difference.
        kept = self.sdk.Noise(7, 3)
        for i in range(3000):
            x, y, z = i * 37 % 101 / 7 - 5, i % 29 / 5 - 2 if i % 3 else 0.0, i * 53 % 97 / 9
            self.assertEqual(kept.at3(x, y, z), self.sdk.Noise(7, 3).at3(x, y, z))
            if y == 0:
                self.assertEqual(kept.at(x, z), kept.at3(x, y, z))
        dice = self.sdk.Dice(-1, 3, -4, 9)
        self.assertEqual([dice.throw() for _ in range(3)], [3_256_867_271, 1_349_137_909, 1_475_694_183])
        self.assertTrue(all(-2 <= dice.between(-2, 2) <= 2 for _ in range(100)) and not dice.chance(0.0) and dice.chance(1.0))

    def test_flint_asks_for_chunks(self):
        make = self.run_.events.make_chunk
        self.assertEqual(make(self.wanted(1, 1)).value.palette, ["minecraft:air", "stone"])
        self.assertIn("ValueError: too far", make(self.wanted(6, 1)).value)
        self.assertEqual(make(self.wanted(1, 1, "sea")).value, "there is no land `sea`, only hills")

    def test_areas(self):
        a = self.sdk.Area(3, 2, 4)
        self.assertEqual((len(a.blocks), a[0, 0, 0], a[9, 0, 0]), (24, "", ""))
        a[2, 1, 3] = "stone"
        a[3, 0, 0] = "dirt"
        self.assertEqual((a.blocks[23], a[2, 1, 3], a.palette), (1, "minecraft:stone", ["", "minecraft:stone"]))
        a.set_data(1, 0, 0, "{a:2}")
        self.assertEqual(a.data(1, 0, 0), "{a:2}")
        a.fill("stone")
        self.assertEqual((a.data(1, 0, 0), a.count()), (None, [("minecraft:stone", 24)]))
        a = self.sdk.Area(4, 1, 1)
        for x, block in enumerate(["minecraft:oak_stairs[facing=east]", "minecraft:oak_stairs[facing=west]", "minecraft:oak_planks", ""]):
            a[x, 0, 0] = block
        b = a.copy()
        self.assertEqual((a.replace("oak_stairs", "stone"), [a[x, 0, 0] for x in range(4)]), (2, ["minecraft:stone", "minecraft:stone", "minecraft:oak_planks", ""]))
        self.assertEqual((b.replace("oak_stairs[facing=west]", "stone"), b[0, 0, 0], b[1, 0, 0]), (1, "minecraft:oak_stairs[facing=east]", "minecraft:stone"))
        self.run_.enable()
        b.place((1, 2, 3), turn="right")
        ((_, at, area, placing),) = self.run_.take()
        self.assertEqual((at.x, area.width, area.blocks, placing.turn, placing.updates), (1, 4, b.blocks, self.run_.types.TemplateTurn.RIGHT, False))


class Standing(unittest.TestCase):
    """People and texts that a plugin has standing around."""

    CODE = """
from flint_plugin import *

kills = 0

@npc((10, 64, -3), "Otto", skin="Notch", watches=8, holds="bread")
def keeper(player, npc):
    player.send_message(f"Hi from {npc.id}")
    return "whatever"

def here(npc):
    server.broadcast(f"here {npc.id}")

async def ouch(player):
    player.send_message("Ouch")

npc(at=(10.5, 64, 3), equipment={"head": "iron_helmet"}, on_hit=ouch, on_spawn=here)
npc(at=(0, 64, 0, "nether"))
hologram(at=(0, 66, 0, "nether"), text=["Welcome", "here"], scale=2)

@hologram(at=(0, 65, 0, "nether"), every="1s")
def best():
    return ["Best", kills]

@on.wake
def wake(player):
    global kills
    kills += 1
"""

    def test_standing(self):
        in_play, there, timers, ids = {"Dimension.NETHER"}, {}, [], iter(range(21, 99))

        def spawn(*values):
            there[id := next(ids)] = values
            return id

        def schedule(first, again):
            timers.append(again)
            return 70 + len(timers)

        def entity(id):
            return t.Entity(**{name: None for name in t.Entity.__dataclass_fields__} | {"id": id})

        run = Run(self.CODE, spawn_npc=spawn, spawn_entity=spawn, schedule=schedule, dimensions=[])
        t = run.types
        run.answers["is_in_play"] = lambda at: repr(at.dimension) in in_play
        run.answers["get_entity"] = lambda id: entity(id) if id in there else None
        asked = lambda: [one for one in run.take() if one[0] not in ("is_in_play", "get_entity")]
        run.plugin.enable()
        first = asked()
        self.assertEqual([what for what, *_ in first], ["spawn_npc", "set_saved", "spawn_entity", "set_saved", "spawn_entity", "set_saved", "schedule", "schedule"])
        self.assertEqual([values[-1] for what, *values in first if what == "spawn_entity"], ['{"billboard":"center","scale":2,"text":"Welcome\\nhere"}', '{"billboard":"center","text":"Best\\n0"}'])
        # Their place comes into play. (Whole numbers are the middle of that block.)
        in_play.add("Dimension.OVERWORLD")
        run.events.on_timer(72)
        came = asked()
        self.assertEqual([what for what, *_ in came], ["spawn_npc", "set_equipment", "set_saved", "spawn_npc", "set_equipment", "set_saved", "broadcast"])
        self.assertEqual((came[0][1].x, came[0][1].z, came[0][2].name, came[3][1].x), (10.5, -2.5, "Otto", 10.5))
        self.assertEqual(came[-1], ("broadcast", "here 25"))
        run.events.on_timer(72)
        self.assertEqual(asked(), [])
        # A click is told once and with whom it was, and what comes of it answers nothing.
        steve = run.player()
        for id, hand in ((24, t.Hand.MAIN_HAND), (24, t.Hand.OFF_HAND), (25, t.Hand.MAIN_HAND)):
            self.assertEqual(run.events.on_interact_entity(steve, entity(id), hand), t.Outcome.ALLOW)
        for id in (25, 24):
            self.assertEqual(run.events.on_blow(steve, t.Blow(**{name: None for name in t.Blow.__dataclass_fields__} | {"target": entity(id)})), t.Heard.HEARD)
        self.assertEqual(asked(), [("send_message", 1, "Hi from 24"), ("send_message", 1, "Ouch")])
        # A text is asked for again, and changed if it is another one.
        run.events.on_timer(71)
        run.events.on_wake(steve)
        run.events.on_timer(71)
        self.assertEqual(asked(), [("merge_entity_data", 23, '{"text":"Best\\n1"}')])
        # Who is gone, with their chunk or by somebody's hand, comes back.
        there.clear()
        run.events.on_timer(72)
        self.assertEqual([what for what, *_ in asked() if what.startswith("spawn")], ["spawn_npc"] * 3 + ["spawn_entity"] * 2)

    def test_a_click_said_with_one_who_comes_later(self):
        run = Run("from flint_plugin import *", dimensions=[], spawn_npc=5)
        with self.assertRaises(TypeError) as told:
            run.sdk.server.spawn_npc((0, 64, 0), name="Bob", on_click=print)
        self.assertIn("nobody calls it there: @on.interact_entity", str(told.exception))

    def test_what_is_wrong_with_them(self):
        for code, said in {
            'npc((0, 0, 0), "A", colour=1)': "colour",
            '@npc((0, 0, 0), "A")\ndef eat(player, npc, a, b): ...': "is told (player, npc)",
            "hologram((0, 0, 0))": "has no `text`",
            'npc("A")': "at is 'A', not a place",
            'npc((0, 0, 0), "A", on_eat=print)': "nobody calls 'on_eat'",
        }.items():
            with self.assertRaises(RuntimeError, msg=code) as told:
                Run("from flint_plugin import *\n" + code)
            self.assertIn(said, str(told.exception))


if __name__ == "__main__":
    unittest.main()
