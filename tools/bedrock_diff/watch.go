package main

import (
	"bufio"
	"context"
	"encoding/binary"
	"flag"
	"fmt"
	"io"
	"log/slog"
	"math"
	"net"
	"os"
	"os/exec"
	"reflect"
	"sort"
	"strings"
	"time"
)

// watch asks whether a Bedrock player who saw everything happen sees the same world as one
// who joins afterwards. A player watches while a command runs (one of the random tests in
// tools/parity, which build, click and break by the thousand); then a second player joins at
// the same place, and the blocks, the water in them, the data of signs, chests and the like
// and the creatures with all they wear are compared. The server must run already, with Java
// and Bedrock on and RCON.
//
//	bedrock_diff watch -rcon 127.0.0.1:28412 -password parity -at "8 130 40" python3 use_fuzz.py ...
func watch(args []string) int {
	fs := flag.NewFlagSet("watch", flag.ExitOnError)
	url := fs.String("url", "http://"+localIP()+":19132", "where the server listens for Bedrock")
	console := fs.String("rcon", "127.0.0.1:25575", "its RCON")
	password := fs.String("password", "", "its RCON password")
	at := fs.String("at", "0 -50 0", "where the two stand (they fly)")
	most := fs.Int("most", 30, "how many differences to print")
	_ = fs.Parse(args)
	rc, err := dialRcon(*console, *password)
	if err != nil {
		fmt.Println("FAIL: rcon:", err)
		return 2
	}
	log := slog.New(slog.NewTextHandler(os.Stderr, &slog.HandlerOptions{Level: slog.LevelError + 4}))
	join := func(name string) (*Client, error) {
		c, err := Dial(context.Background(), "flint", *url, name, log)
		if err != nil {
			return nil, err
		}
		c.State(func() { c.forget, c.recs = true, nil })
		c.Ticks(40)
		rc.cmd("gamemode spectator " + name)
		rc.cmd("tp " + name + " " + *at)
		arrived := func() bool {
			n := len(c.World.chunks)
			return c.Teleports > 0 && n > 40 && len(c.World.pending) == 0 && len(c.World.want) == 0
		}
		if !c.WaitFor(400, arrived) {
			return c, fmt.Errorf("%s never saw the place: teleports %d, chunks %d, half sent %d, at %v", name, c.Teleports, len(c.World.chunks), len(c.World.pending), c.Pos)
		}
		c.Ticks(60)
		return c, nil
	}
	old, err := join("Watcher")
	if err != nil {
		fmt.Println("FAIL:", err)
		return 2
	}
	defer old.Close()
	if fs.NArg() > 0 {
		run := exec.Command(fs.Arg(0), fs.Args()[1:]...)
		run.Stdout, run.Stderr = os.Stdout, os.Stderr
		if err := run.Run(); err != nil {
			fmt.Println("(the command ended with", err, "\b)")
		}
	}
	rc.cmd("tick rate 20")
	rc.cmd("tick freeze")
	old.Ticks(40)
	fresh, err := join("Fresh")
	if err != nil {
		fmt.Println("FAIL:", err)
		return 2
	}
	defer fresh.Close()
	old.Ticks(20)
	diffs := sights(old, fresh)
	rc.cmd("tick unfreeze")
	for i, d := range diffs {
		if i == *most {
			fmt.Println("...")
			break
		}
		fmt.Println(d)
	}
	for _, c := range []*Client{old, fresh} {
		for _, p := range c.World.Problems {
			fmt.Println(c.Name, "problem:", p)
		}
		for i, r := range c.recs {
			if i < 10 {
				fmt.Printf("%s could not read a packet: %d %s\n", c.Name, r.ID, r.Err)
			}
		}
		if c.Disconnect != "" {
			fmt.Println(c.Name, "was thrown out:", c.Disconnect)
		}
	}
	fmt.Printf("%d chunks, %d blocks with data, %d creatures and things: %d differ\n", len(fresh.World.chunks), len(fresh.World.Actors), len(fresh.Ents), len(diffs))
	if len(diffs) > 0 {
		return 1
	}
	return 0
}

// sights lists what two players at the same place see differently: first the one who was
// there all along, then the one who just came.
func sights(old, fresh *Client) []string {
	old.mu.Lock()
	defer old.mu.Unlock()
	fresh.mu.Lock()
	defer fresh.mu.Unlock()
	var out []string
	a, b := old.World, fresh.World
	keys := map[[3]int32]bool{}
	for k := range a.subs {
		keys[k] = true
	}
	for k := range b.subs {
		keys[k] = true
	}
	var order [][3]int32
	for k := range keys {
		col := [2]int32{k[0], k[2]}
		if a.chunks[col] && b.chunks[col] {
			order = append(order, k)
		}
	}
	sort.Slice(order, func(i, j int) bool { return fmt.Sprint(order[i]) < fmt.Sprint(order[j]) })
	for _, k := range order {
		for i := range 4096 {
			x, y, z := int(k[0])<<4|i>>8, int(k[1])<<4|i&15, int(k[2])<<4|i>>4&15
			if p, q := a.Block(x, y, z), b.Block(x, y, z); p != q {
				out = append(out, fmt.Sprintf("block %d %d %d: %08x, a newcomer sees %08x", x, y, z, p, q))
			}
			if p, q := a.Extra(x, y, z), b.Extra(x, y, z); p != q {
				out = append(out, fmt.Sprintf("second layer %d %d %d: %08x, a newcomer sees %08x (in %08x)", x, y, z, p, q, b.Block(x, y, z)))
			}
		}
	}
	var where [][3]int32
	for p := range b.Actors {
		where = append(where, p)
	}
	sort.Slice(where, func(i, j int) bool { return fmt.Sprint(where[i]) < fmt.Sprint(where[j]) })
	for _, p := range where {
		at, x, y := p, a.Actors[p], b.Actors[p]
		if p, q := unlike(x, y), unlike(y, x); len(p) != 1 || len(q) != 1 || !reflect.DeepEqual(p, q) {
			out = append(out, fmt.Sprintf("data of the block at %v: %v\n    a newcomer is told %v", at, p, q))
		}
	}
	ids := map[uint64]bool{}
	was, is := plain(old.Ents), plain(fresh.Ents)
	for id := range was {
		ids[id] = true
	}
	for id := range is {
		ids[id] = true
	}
	delete(ids, old.RuntimeID)
	delete(ids, fresh.RuntimeID)
	var all []uint64
	for id := range ids {
		all = append(all, id)
	}
	sort.Slice(all, func(i, j int) bool { return all[i] < all[j] })
	for _, id := range all {
		x, y := was[id], is[id]
		switch {
		case y == nil:
			out = append(out, fmt.Sprintf("%s %d at %v: a newcomer does not see it", x.Type, id, x.Pos))
			continue
		case x == nil:
			out = append(out, fmt.Sprintf("%s %d at %v: only a newcomer sees it", y.Type, id, y.Pos))
			continue
		}
		say := func(what string, p, q any) {
			out = append(out, fmt.Sprintf("%s %d at %v: %s %v, a newcomer is told %v", x.Type, id, y.Pos, what, p, q))
		}
		if x.Type != y.Type {
			say("is a", x.Type, y.Type)
		}
		p, q := old.rides(x), fresh.rides(y)
		if p != q {
			say("rides", p, q)
		}
		// (A rider is where its seat is, and time stands still between two reports of a place.)
		for i := range 3 {
			if q == 0 && math.Abs(float64(x.Pos[i]-y.Pos[i])) > 1.1 {
				say("stands at", x.Pos, y.Pos)
				break
			}
		}
		for k := range y.Meta {
			if !reflect.DeepEqual(x.Meta[k], y.Meta[k]) {
				say(fmt.Sprintf("data %d", k), x.Meta[k], y.Meta[k])
			}
		}
		for k := range y.Attributes {
			if x.Attributes[k].Value != y.Attributes[k].Value {
				say(k, x.Attributes[k].Value, y.Attributes[k].Value)
			}
		}
		for i := range y.Gear {
			if x.Gear[i].NetworkID != y.Gear[i].NetworkID || x.Gear[i].Count != y.Gear[i].Count || !reflect.DeepEqual(x.Gear[i].NBTData, y.Gear[i].NBTData) {
				say(fmt.Sprintf("gear %d", i), x.Gear[i], y.Gear[i])
			}
		}
	}
	return out
}

// rides is the unique id of what an entity sits on, if that is still there.
func (c *Client) rides(e *Ent) int64 {
	on := c.Rides[e.UniqueID]
	for _, v := range c.Ents {
		if v.UniqueID == on {
			return on &^ second
		}
	}
	return 0
}

// second tells the two numbers of a block display apart, which comes anew under the other one
// when it moved (steps.rs).
const second = 1 << 29

// plain is who is there, block displays under their own number.
func plain(ents map[uint64]*Ent) map[uint64]*Ent {
	out := map[uint64]*Ent{}
	for id, e := range ents {
		if e.Type == "minecraft:falling_block" {
			id &^= second
		}
		out[id] = e
	}
	return out
}

// unlike is what a holds that b lacks or has otherwise.
func unlike(a, b map[string]any) map[string]any {
	if a == nil {
		return nil
	}
	out := map[string]any{"id": a["id"]}
	for k, v := range a {
		if k == "animation" {
			continue // a pot that shakes: nothing that stays
		}
		if w, ok := b[k]; !ok || !reflect.DeepEqual(v, w) {
			out[k] = v
		}
	}
	return out
}

// rcon is a connection to a server's console.
type rcon struct {
	conn net.Conn
	r    *bufio.Reader
}

func dialRcon(addr, password string) (*rcon, error) {
	conn, err := net.DialTimeout("tcp", addr, 5*time.Second)
	if err != nil {
		return nil, err
	}
	c := &rcon{conn, bufio.NewReader(conn)}
	if id, _, err := c.ask(3, password); err != nil || id < 0 {
		return nil, fmt.Errorf("refused: %v", err)
	}
	return c, nil
}

func (c *rcon) ask(kind int32, text string) (int32, string, error) {
	b := make([]byte, 0, len(text)+14)
	b = binary.LittleEndian.AppendUint32(b, uint32(len(text)+10))
	b = binary.LittleEndian.AppendUint32(b, 1)
	b = binary.LittleEndian.AppendUint32(b, uint32(kind))
	b = append(append(b, text...), 0, 0)
	if _, err := c.conn.Write(b); err != nil {
		return 0, "", err
	}
	var head [12]byte
	if _, err := io.ReadFull(c.r, head[:]); err != nil {
		return 0, "", err
	}
	rest := make([]byte, binary.LittleEndian.Uint32(head[:])-8)
	if _, err := io.ReadFull(c.r, rest); err != nil {
		return 0, "", err
	}
	return int32(binary.LittleEndian.Uint32(head[4:])), strings.TrimRight(string(rest), "\x00"), nil
}

func (c *rcon) cmd(line string) string {
	_, said, err := c.ask(2, line)
	if err != nil {
		fmt.Println("rcon:", err)
	}
	return said
}
