package main

import (
	"archive/zip"
	"context"
	"encoding/json"
	"flag"
	"fmt"
	"io"
	"log/slog"
	"math"
	"os"
	"os/signal"
	"path/filepath"
	"reflect"
	"sort"
	"strings"
	"syscall"
	"time"
	"unicode/utf8"
)

// listen joins a running Flint and reads everything it sends for a while, the way a client that
// tolerates nothing would: packets that do not decode, numbers that are none (NaN, endless) and
// texts that are no text are printed. It comes back when it is sent away, and says what it found
// when the time is up or it is told to stop (Ctrl+C).
//
//	bedrock_diff listen -url http://127.0.0.1:19132 -for 60s
//
// With -keep it writes what it was given before it came in to a folder: the files of the resource
// packs, and the blocks and items of the server's own (tools/plugin_fuzz/packs.py checks them).
func listen(args []string) int {
	fs := flag.NewFlagSet("listen", flag.ExitOnError)
	url := fs.String("url", "http://"+localIP()+":19132", "where the server listens for Bedrock")
	long := fs.Duration("for", time.Minute, "how long")
	name := fs.String("name", "Listener", "the player's name")
	folder := fs.String("keep", "", "a folder for the resource packs and the definitions of blocks and items")
	_ = fs.Parse(args)
	log := slog.New(slog.NewTextHandler(os.Stderr, &slog.HandlerOptions{Level: slog.LevelError + 4}))
	until, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()
	until, done := context.WithTimeout(until, *long)
	defer done()
	found, first, seen, joins := map[string]int{}, map[string]string{}, map[string]int{}, 0
	note := func(what, example string) {
		if found[what]++; found[what] == 1 {
			first[what] = time.Now().UTC().Format("15:04:05 ") + example
		}
	}
	for until.Err() == nil {
		c, err := Dial(context.Background(), "flint", *url, *name, log)
		if err != nil {
			fmt.Println("cannot join:", err)
			time.Sleep(2 * time.Second)
			continue
		}
		joins++
		if *folder != "" {
			if err := c.keep(*folder); err != nil {
				fmt.Println("cannot keep the packs:", err)
			}
			*folder = ""
		}
		why := ""
		for until.Err() == nil && why == "" {
			time.Sleep(250 * time.Millisecond)
			var recs []Rec
			c.State(func() { recs, c.recs, why = c.recs, nil, c.Disconnect })
			for _, r := range recs {
				if !r.FromServer {
					continue
				}
				kind := strings.TrimPrefix(fmt.Sprintf("%T", r.Pk), "*packet.")
				seen[kind]++
				if r.Err != "" {
					note(kind+": "+r.Err, fmt.Sprintf("%.200x", r.Payload))
				} else if at := odd(reflect.ValueOf(r.Pk), "", 0); at != "" {
					note(kind+at, fmt.Sprintf("%.300s", fmt.Sprintf("%+v", r.Pk)))
				}
			}
		}
		if why != "" {
			fmt.Println(time.Now().UTC().Format("15:04:05"), "sent away:", why)
		}
		c.Close()
	}
	n := 0
	for _, k := range seen {
		n += k
	}
	fmt.Printf("%d joins, %d packets of %d kinds, %d of them wrong in %d ways\n", joins, n, len(seen), total(found), len(found))
	keys := make([]string, 0, len(found))
	for k := range found {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	for _, k := range keys {
		fmt.Printf("%6d %s\n       %s\n", found[k], k, first[k])
	}
	return min(len(found), 1)
}

// keep writes the packs' files, and what the server says of its own blocks and items.
func (c *Client) keep(folder string) error {
	for _, p := range c.conn.ResourcePacks() {
		r, err := zip.NewReader(io.NewSectionReader(readerAt{p.ReadAt}, 0, int64(p.Len())), int64(p.Len()))
		if err != nil {
			return err
		}
		to := filepath.Join(folder, p.UUID().String())
		if err := os.MkdirAll(to, 0o755); err != nil {
			return err
		}
		if err := os.CopyFS(to, r); err != nil {
			return err
		}
	}
	data := c.conn.GameData()
	for name, what := range map[string]any{"blocks": data.CustomBlocks, "items": data.Items} {
		text, err := json.Marshal(what)
		if err != nil {
			return err
		}
		if err := os.WriteFile(filepath.Join(folder, name+".json"), text, 0o644); err != nil {
			return err
		}
	}
	return nil
}

func total(m map[string]int) (n int) {
	for _, k := range m {
		n += k
	}
	return
}

// odd says where a value holds a number that is none, or a text that is no text.
func odd(v reflect.Value, at string, deep int) string {
	if deep > 12 {
		return ""
	}
	switch v.Kind() {
	case reflect.Float32, reflect.Float64:
		if f := v.Float(); math.IsNaN(f) || math.IsInf(f, 0) {
			return fmt.Sprintf("%s is %v", at, f)
		}
	case reflect.String:
		if !utf8.ValidString(v.String()) {
			return at + " is no text"
		}
	case reflect.Pointer, reflect.Interface:
		if !v.IsNil() {
			return odd(v.Elem(), at, deep+1)
		}
	case reflect.Struct:
		for i := range v.NumField() {
			if s := odd(v.Field(i), at+"."+v.Type().Field(i).Name, deep+1); s != "" {
				return s
			}
		}
	case reflect.Slice, reflect.Array:
		if k := v.Type().Elem().Kind(); k == reflect.Uint8 || k == reflect.Uint32 || k == reflect.Int32 {
			return ""
		}
		for i := range v.Len() {
			if s := odd(v.Index(i), at+"[]", deep+1); s != "" {
				return s
			}
		}
	case reflect.Map:
		for it := v.MapRange(); it.Next(); {
			if s := odd(it.Value(), fmt.Sprintf("%s[%v]", at, it.Key()), deep+1); s != "" {
				return s
			}
		}
	}
	return ""
}
