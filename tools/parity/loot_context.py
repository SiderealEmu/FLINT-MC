#!/usr/bin/env python3
"""Which loot tables and item modifiers `/loot` and `/item modify` refuse ("Argument validation
failed"), on a vanilla server and on Flint.

  python3 loot_context.py VANILLA_RCON FLINT_RCON PASSWORD VANILLA_LOOT_TABLE_FOLDER
"""
import pathlib
import sys

from vanilla_run import Rcon

INLINE = [
    '{pools:[{rolls:1,entries:[{type:"minecraft:item",name:"minecraft:stone",modifier:%s}]}]}' % f
    for f in [
        '{type:"minecraft:copy_name",source:"this"}',
        '{type:"minecraft:copy_name",source:"block_entity"}',
        '{type:"minecraft:copy_name",source:"attacker"}',
        '{type:"minecraft:copy_components",source:"tool",include:["minecraft:damage"]}',
        '{type:"minecraft:copy_custom_data",source:"this",ops:[{source:"a",target:"b",op:"replace"}]}',
        '{type:"minecraft:copy_custom_data",source:{type:"minecraft:context",target:"block_entity"},ops:[{source:"a",target:"b",op:"replace"}]}',
        '{type:"minecraft:fill_player_head",entity:"this"}',
        '{type:"minecraft:fill_player_head",entity:"attacking_player"}',
        '{type:"minecraft:set_name",name:"x",entity:"attacker"}',
        '{type:"minecraft:set_name",name:"x",entity:"this"}',
        '{type:"minecraft:copy_state",block:"minecraft:furnace",properties:["lit"]}',
        '{type:"minecraft:apply_bonus",enchantment:"minecraft:fortune",formula:"minecraft:ore_drops"}',
        '{type:"minecraft:enchanted_count_increase",enchantment:"minecraft:looting",count:1}',
        '{type:"minecraft:enchant_randomly",include_additional_cost_component:true}',
        '{type:"minecraft:enchant_randomly"}',
        '{type:"minecraft:set_count",count:{type:"minecraft:score",target:{type:"minecraft:context",target:"this"},score:"a"}}',
        '{type:"minecraft:set_count",count:{type:"minecraft:score",target:{type:"minecraft:context",target:"attacker"},score:"a"}}',
        '{type:"minecraft:set_count",count:3,condition:{type:"minecraft:killed_by_player"}}',
        '{type:"minecraft:copy_name",source:"attacker",condition:{type:"minecraft:killed_by_player"}}',
        '{type:"minecraft:copy_name",source:"attacker",condition:{type:"minecraft:inverted",term:{type:"minecraft:killed_by_player"}}}',
        '{type:"minecraft:copy_name",source:"attacker",condition:{type:"minecraft:inverted",term:{type:"minecraft:survives_explosion"}}}',
        '{type:"minecraft:copy_name",source:"attacker",condition:{type:"minecraft:any_of",terms:[{type:"minecraft:killed_by_player"},{type:"minecraft:match_tool"}]}}',
        '{type:"minecraft:copy_name",source:"attacker",condition:{type:"minecraft:all_of",terms:[{type:"minecraft:weather_check"},{type:"minecraft:match_block",blocks:"stone"}]}}',
        '[{type:"minecraft:set_count",count:2},{type:"minecraft:copy_name",source:"attacker"}]',
        '{type:"minecraft:sequence",functions:[{type:"minecraft:copy_name",source:"attacker"}]}',
        '{type:"minecraft:filtered",item_filter:{},on_pass:{type:"minecraft:copy_name",source:"attacker"}}',
    ]
] + [
    '{pools:[{rolls:1,entries:[{type:"minecraft:loot_table",value:"minecraft:entities/zombie"}]}]}',
    '{pools:[{rolls:1,entries:[{type:"minecraft:loot_table",value:"minecraft:chests/igloo_chest"}]}]}',
    '{pools:[{rolls:1,condition:{type:"minecraft:killed_by_player"},entries:[{type:"minecraft:loot_table",value:"minecraft:entities/zombie"}]}]}',
]


def kind(answer):
    return answer if "validation failed" in answer or "<--[HERE]" in answer or "Failed" in answer else "rolled"


def main():
    a, b = (Rcon(int(p), sys.argv[3]) for p in sys.argv[1:3])
    folder = pathlib.Path(sys.argv[4])
    tables = sorted("minecraft:" + str(f.relative_to(folder).with_suffix("")) for f in folder.rglob("*.json"))
    commands = []
    for t in tables + INLINE:
        commands += [f"loot spawn 0 -50 0 loot {t}", f"loot spawn 0 -50 0 fish {t} 0 -60 0 minecraft:fishing_rod"]
    for t in INLINE[:26]:
        commands.append("item modify block 0 -40 0 container.0 " + t.split("modifier:", 1)[1][:-5])
    for c in (a, b):
        c.cmd("forceload add 0 0")
        c.cmd("setblock 0 -40 0 minecraft:chest{Items:[{Slot:0b,id:\"minecraft:stone\",count:1}]}")
    wrong, refused = 0, 0
    for c in commands:
        va, vb = a.cmd(c), b.cmd(c)
        refused += "validation failed" in va
        if kind(va) != kind(vb):
            wrong += 1
            if wrong <= 40:
                print(f"{c[:260]}\n   vanilla: {va[:160]}\n   flint:   {vb[:160]}")
    for c in (a, b):
        c.cmd("kill @e[type=item]")
    print(f"{len(commands) - wrong} of {len(commands)} the same ({refused} refused by vanilla)")
    sys.exit(wrong > 0)


main()
