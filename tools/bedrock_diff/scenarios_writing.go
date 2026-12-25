package main

import (
	"fmt"
	"os"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// written is what a client was told since mark of a block and of what it holds: the editor of
// a sign, the block and its data, sounds and sparkles, words over the hotbar, its hand.
func (c *Client) written(mark int, at protocol.BlockPos) string {
	parts := []string{"hand " + c.inHand()}
	c.State(func() {
		if n := c.held().Stack.NBTData; len(n) > 0 {
			parts = append(parts, fmt.Sprintf("its data %v", n))
		}
		for _, r := range c.recs[mark:] {
			switch p := r.Pk.(type) {
			case *packet.OpenSign:
				parts = append(parts, fmt.Sprintf("editor front=%v", p.FrontSide))
			case *packet.ContainerClose:
				if r.FromServer {
					parts = append(parts, fmt.Sprintf("closed type %d by server %v", int8(p.ContainerType), p.ServerSide))
				}
			case *packet.Text:
				parts = append(parts, fmt.Sprintf("says %d %s %v", p.TextType, p.Message, p.Parameters))
			}
		}
	})
	return strings.Join(append(parts, c.saidOf(mark, 0, nil), c.madeOf(mark, at)), " | ")
}

// writeSign closes the editor of a sign with these words on its sides, as the game does: it
// sends back the whole data of the block.
func (c *Client) writeSign(id string, at protocol.BlockPos, front, back string) {
	side := func(text string) map[string]any {
		return map[string]any{"Text": text, "TextOwner": "", "SignTextColor": int32(-16777216), "HideGlowOutline": byte(0),
			"IgnoreLighting": byte(0), "PersistFormatting": byte(1), "FilteredText": ""}
	}
	c.Send(&packet.BlockActorData{Position: at, NBTData: map[string]any{
		"id": id, "x": at[0], "y": at[1], "z": at[2], "isMovable": byte(1), "IsWaxed": byte(0), "LockedForEditingBy": int64(-1),
		"FrontText": side(front), "BackText": side(back),
	}})
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "signs", What: "signs put up, written on, dyed, made to glow, waxed, by one and by two players (run with -only)",
		Measure: true,
		Spot:    [2]int{1340, 900},
		Run:     runSigns,
	}, &Scenario{
		Name: "books", What: "books written page by page, signed, read, and put on lecterns (run with -only)",
		Measure: true,
		Spot:    [2]int{1380, 900},
		Run:     runBooks,
	})
}

func runSigns(e *Env) {
	a, b := e.Join("Writer"), e.Join("Reader")
	sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
	x, z := float64(sx)+0.5, float64(sz)+0.5
	e.Place(a, x, z)
	e.Place(b, x+2, z)
	a.Look(0, 30)
	b.Look(0, 30)
	only := os.Getenv("SIGN")
	top, side, below := [3]float32{0.5, 1, 0.5}, [3]float32{0.5, 0.5, 0}, [3]float32{0.5, 0, 0.5}
	for _, k := range []struct {
		name, item, id string
		on             protocol.BlockPos
		face           int32
		cursor         [3]float32
		at             protocol.BlockPos
	}{
		{"standing", "oak_sign", "Sign", protocol.BlockPos{sx, -61, sz + 2}, 1, top, protocol.BlockPos{sx, -60, sz + 2}},
		{"wall", "birch_sign", "Sign", protocol.BlockPos{sx, -59, sz + 3}, 2, side, protocol.BlockPos{sx, -59, sz + 2}},
		{"hanging", "oak_hanging_sign", "HangingSign", protocol.BlockPos{sx, -57, sz + 2}, 0, below, protocol.BlockPos{sx, -58, sz + 2}},
		{"wall hanging", "cherry_hanging_sign", "HangingSign", protocol.BlockPos{sx, -59, sz + 3}, 2, side, protocol.BlockPos{sx, -59, sz + 2}},
	} {
		if only != "" && only != k.name {
			continue
		}
		e.Phase("set up " + k.name)
		e.Console("fill %d -60 %d %d -56 %d air", sx-1, sz+1, sx+1, sz+3)
		if k.at[1] != -60 {
			e.Console("setblock %d %d %d stone", k.on[0], k.on[1], k.on[2])
		}
		a.Ticks(10)
		step := func(what string, do func()) {
			ma, mb := a.seq(), b.seq()
			e.Phase(k.name + ": " + what)
			do()
			a.Ticks(10)
			e.Check(k.name+", "+what+", writer", true, "%s", a.written(ma, k.at))
			e.Check(k.name+", "+what+", reader", true, "%s", b.written(mb, k.at))
		}
		with := func(c *Client, item string) {
			e.Console("clear %s", c.Name)
			c.Ticks(6)
			if item != "" {
				c.selectSlot(max(0, e.giveItem(c, item)))
			}
			c.Ticks(4)
		}
		front := func(c *Client) { c.useBlock(k.at, 2, [3]float32{0.5, 0.6, 0.4}) }
		// From the other side: behind the sign (a wall sign has none to be seen).
		behind := func() {
			e.Console("tp Writer %.1f -60 %.1f", x, z+4)
			a.Ticks(8)
			a.Look(180, 30)
			a.Ticks(4)
		}
		with(a, k.item)
		with(b, "")
		step("put up", func() { a.useBlock(k.on, k.face, k.cursor) })
		step("reader taps it meanwhile", func() { front(b) })
		step("written", func() { a.writeSign(k.id, k.at, "Hello\nthere", "") })
		step("written again unasked", func() { a.writeSign(k.id, k.at, "Sneaky", "") })
		with(a, "")
		step("tapped", func() { front(a) })
		step("changed", func() { a.writeSign(k.id, k.at, "Hello\nyou\nand §cyou", "") })
		step("reader taps it", func() { front(b) })
		step("reader closes it unchanged", func() { b.writeSign(k.id, k.at, "Hello\nyou\nand §cyou", "") })
		for _, item := range []string{"red_dye", "red_dye", "glow_ink_sac", "glow_ink_sac", "ink_sac", "blue_dye"} {
			with(a, item)
			step(item, func() { front(a) })
			// (The second time the same colour opens the editor, and Mojang's server refuses items
			// while it is open.)
			a.writeSign(k.id, k.at, "Hello\nyou\nand §cyou", "")
			a.Ticks(4)
		}
		with(a, "")
		if !strings.HasPrefix(k.name, "wall") {
			behind()
			step("back tapped", func() { a.useBlock(k.at, 3, [3]float32{0.5, 0.6, 0.6}) })
			step("back written", func() { a.writeSign(k.id, k.at, "Hello\nyou\nand §cyou", "Behind") })
			with(a, "glow_ink_sac")
			step("back glows", func() { a.useBlock(k.at, 3, [3]float32{0.5, 0.6, 0.6}) })
			e.Place(a, x, z)
			a.Look(0, 30)
			a.Ticks(4)
		}
		with(a, "honeycomb")
		step("waxed", func() { front(a) })
		step("honeycomb again", func() { front(a) })
		with(a, "red_dye")
		step("dye on wax", func() { front(a) })
		with(a, "")
		step("wax tapped", func() { front(a) })
		step("written through wax", func() { a.writeSign(k.id, k.at, "Never", "") })
	}
	e.Phase("clean up")
	e.Console("fill %d -60 %d %d -56 %d air", sx-1, sz+1, sx+1, sz+3)
}

func runBooks(e *Env) {
	a, b := e.Join("Author"), e.Join("Librarian")
	sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
	x, z := float64(sx)+0.5, float64(sz)+0.5
	e.Place(a, x, z)
	e.Place(b, x+2, z)
	a.Look(0, 30)
	at := protocol.BlockPos{sx, -60, sz + 2}
	step := func(what string, do func()) {
		ma, mb := a.seq(), b.seq()
		e.Phase(what)
		do()
		a.Ticks(10)
		e.Check(what+", author", true, "%s", a.written(ma, at))
		e.Check(what+", other", true, "%s", b.written(mb, at))
	}
	with := func(c *Client, item string) {
		e.Console("clear %s", c.Name)
		c.Ticks(6)
		if item != "" {
			c.selectSlot(max(0, e.giveItem(c, item)))
		}
		c.Ticks(4)
	}
	edit := func(p packet.BookEdit) func() {
		return func() {
			a.State(func() { p.InventorySlot = int32(a.HeldSlot) })
			a.Send(&p)
		}
	}
	page := func(kind uint32, n int32, text string) func() {
		return edit(packet.BookEdit{ActionType: kind, PageNumber: n, Text: text})
	}
	lectern := func(c *Client) { c.useBlock(at, 1, [3]float32{0.5, 0.9, 0.5}) }
	turn := func(c *Client, n, of byte) func() {
		return func() { c.Send(&packet.LecternUpdate{Page: n, PageCount: of, Position: at}) }
	}
	window := func(c *Client) (w byte) {
		c.State(func() {
			if n := len(c.Opened); n > 0 {
				w = c.Opened[n-1].WindowID
			}
		})
		return w
	}
	with(a, "writable_book")
	step("opened", a.useInAir)
	step("page 1", page(packet.BookActionReplacePage, 0, "One"))
	step("page 2", page(packet.BookActionReplacePage, 1, "Two"))
	step("page 4 of 2", page(packet.BookActionReplacePage, 3, "Four"))
	step("a page before the first", page(packet.BookActionAddPage, 0, "Zero"))
	step("pages change places", edit(packet.BookEdit{ActionType: packet.BookActionSwapPages, PageNumber: 0, SecondaryPageNumber: 1}))
	step("page out", page(packet.BookActionDeletePage, 3, ""))
	step("page 9 out", page(packet.BookActionDeletePage, 8, ""))
	step("a long page", page(packet.BookActionReplacePage, 2, strings.Repeat("abcdefg ", 40)))
	step("a short page again", page(packet.BookActionReplacePage, 2, "§lThree\nlines"))

	e.Console("setblock %d %d %d lectern", at[0], at[1], at[2])
	a.Ticks(10)
	step("empty lectern tapped by the other", func() { lectern(b) })
	step("book and quill on the lectern", func() { lectern(a) })
	step("lectern tapped", func() { lectern(a) })
	step("page 2 turned to", turn(a, 1, 3))
	step("the same page again", turn(a, 1, 3))
	step("page 9 turned to", turn(a, 8, 3))
	step("the other turns back", turn(b, 0, 3))
	step("author closes it", func() { a.Send(&packet.ContainerClose{WindowID: window(a), ContainerType: 25}) })
	step("the other reads", func() { lectern(b) })
	step("author reads too", func() { lectern(a) })
	step("author closes it again", func() { a.Send(&packet.ContainerClose{WindowID: window(a), ContainerType: 25}) })
	step("book taken off", func() { a.punch(at, 1) })
	a.Ticks(20)
	e.Check("in the bag", true, "%s", a.bag())
	e.Console("kill @e[type=item]")

	with(a, "writable_book")
	// (Mojang's server takes the pages of a book only once it was opened.)
	step("another opened", a.useInAir)
	step("page 1 of another", page(packet.BookActionReplacePage, 0, "Once"))
	step("signed", edit(packet.BookEdit{ActionType: packet.BookActionSign, Title: "A Tale", Author: "Author", XUID: ""}))
	step("read", a.useInAir)
	step("written into though signed", page(packet.BookActionReplacePage, 0, "Never"))
	step("signed book on the lectern", func() { lectern(a) })
	step("lectern broken", func() { e.Console("setblock %d %d %d air destroy", at[0], at[1], at[2]) })
	e.Phase("clean up")
	e.Console("fill %d -60 %d %d -56 %d air", sx-1, sz+1, sx+1, sz+3)
	e.Console("kill @e[type=item]")
}
