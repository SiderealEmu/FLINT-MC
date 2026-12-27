package main

// `bedrock_diff hands`: a Bedrock player whose hands another program moves, line by line. The random clicks of
// tools/parity/use_fuzz.py go through it, so that a Bedrock player does what a Java player does.

import (
	"bufio"
	"context"
	"encoding/json"
	"flag"
	"fmt"
	"log/slog"
	"math"
	"os"
	"time"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// order is one line of what the hands are told: turn the head, click a block or break one, or a deed (deeds.go).
type order struct {
	Do         string
	Yaw, Pitch float32
	Sneak      bool
	At         [3]int32
	Face       int32
	Spot       [3]float32
	Place      [3]float64
	// Of deeds: whom, how many ticks it takes, the keys held down, places in screens, how many, and words.
	Who               string
	Ticks             int
	Forward, Strafe   float64
	Jump, Sprint      bool
	From, To          string
	Slot, Into, Count int
	Text              string
}

func hands(args []string) int {
	fs := flag.NewFlagSet("hands", flag.ExitOnError)
	url := fs.String("url", "http://"+localIP()+":19132", "where the server listens for Bedrock")
	name := fs.String("name", "Clicker", "the player's name")
	deeds := fs.Bool("deeds", false, "walk, fall and do what deeds.go knows, a line for each")
	_ = fs.Parse(args)
	log := slog.New(slog.NewTextHandler(os.Stderr, &slog.HandlerOptions{Level: slog.LevelError + 4}))
	c, err := Dial(context.Background(), "flint", *url, *name, log)
	if err != nil {
		fmt.Println("FAIL:", err)
		return 2
	}
	defer c.Close()
	c.State(func() { c.forget, c.still = !*deeds, !*deeds })
	c.Ticks(40)
	fmt.Println("here")
	in := bufio.NewScanner(os.Stdin)
	for in.Scan() {
		var o order
		if err := json.Unmarshal(in.Bytes(), &o); err != nil {
			fmt.Println("FAIL:", err)
			return 2
		}
		if o.Do == "bag" {
			c.State(func() { fmt.Println(c.bag()) })
			continue
		}
		if *deeds {
			if problem := c.deed(o); problem != "" {
				fmt.Println("PROBLEM:", problem)
			} else {
				fmt.Println("done")
			}
			continue
		}
		c.follow(o)
		// The server answers the close of a screen, open or not, after what came before it.
		var n int
		c.State(func() { n = c.closes })
		c.Send(&packet.ContainerClose{WindowID: 0xfe})
		if !c.until(func() bool { return c.closes > n }) {
			fmt.Println("FAIL: no answer", c.Disconnect)
			return 2
		}
		fmt.Println("done")
	}
	return 0
}

// until waits for something, looking again and again.
func (c *Client) until(cond func() bool) (is bool) {
	for end := time.Now().Add(5 * time.Second); !is && time.Now().Before(end); time.Sleep(time.Millisecond) {
		c.State(func() { is = cond() })
	}
	return is
}

// bag tells what the player knows of the own belongings, as JSON: window, place, item and count.
func (c *Client) bag() string {
	out := [][4]any{}
	for _, w := range []uint32{protocol.WindowIDInventory, protocol.WindowIDOffHand, protocol.WindowIDArmour} {
		for i, it := range c.Inventory[w] {
			if it.Stack.NetworkID != 0 && it.Stack.Count > 0 {
				out = append(out, [4]any{w, i, c.itemName(it.Stack.NetworkID), it.Stack.Count})
			}
		}
	}
	s, _ := json.Marshal(out)
	return string(s)
}

func (c *Client) follow(o order) {
	var out packet.Packet
	if o.Do == "stand" {
		// (A teleport is on its way there.)
		near := func() bool {
			return math.Abs(c.Pos[0]-o.Place[0])+math.Abs(c.Pos[1]-o.Place[1])+math.Abs(c.Pos[2]-o.Place[2]) < 0.01
		}
		c.until(near)
		c.State(func() { out = c.step() })
		c.write(out)
		return
	}
	c.State(func() {
		c.Yaw, c.Pitch, c.ctl.Sneak = o.Yaw, o.Pitch, o.Sneak
		held := protocol.ItemInstance{}
		if inv := c.Inventory[protocol.WindowIDInventory]; c.HeldSlot < len(inv) {
			held = inv[c.HeldSlot]
		}
		pos := protocol.BlockPos(o.At)
		tx := protocol.UseItemTransactionData{
			ActionType: protocol.UseItemActionClickBlock, TriggerType: protocol.TriggerTypePlayerInput,
			BlockPosition: pos, BlockFace: o.Face, HotBarSlot: int32(c.HeldSlot), HeldItem: held,
			Position:         vec3(c.Pos[0], c.Pos[1]+eyeHeight, c.Pos[2]),
			ClickedPosition:  vec3(float64(o.Spot[0]), float64(o.Spot[1]), float64(o.Spot[2])),
			BlockRuntimeID:   c.World.Block(int(pos[0]), int(pos[1]), int(pos[2])),
			ClientPrediction: protocol.ClientPredictionSuccess,
		}
		switch o.Do {
		case "break":
			tx.ActionType = protocol.UseItemActionBreakBlock
			c.itemUse = &tx
			for _, a := range []int32{protocol.PlayerActionStartBreak, protocol.PlayerActionPredictDestroyBlock} {
				c.blockActions = append(c.blockActions, protocol.PlayerBlockAction{Action: a, BlockPos: pos, Face: o.Face})
			}
		case "use":
			tx.ActionType, tx.BlockFace = protocol.UseItemActionClickAir, 255
			out = &packet.InventoryTransaction{TransactionData: &tx}
			return
		case "click":
			out = &packet.InventoryTransaction{TransactionData: &tx}
			return
		}
		out = c.step()
	})
	c.write(out)
}
