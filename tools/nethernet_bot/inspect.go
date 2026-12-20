package main

import (
	"bufio"
	"bytes"
	"encoding/hex"
	"fmt"
	"os"
	"strconv"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// dumped is one packet of a DUMP file.
type dumped struct {
	ms      string
	server  bool
	id      uint32
	payload []byte
}

// readDump reads a DUMP file. The client always speaks first (RequestNetworkSettings), so
// every line from another address than the first line's is the server's.
func readDump(path string) ([]dumped, error) {
	f, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	var out []dumped
	client := ""
	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 64<<20), 64<<20)
	for sc.Scan() {
		fs := strings.Fields(sc.Text())
		if len(fs) != 5 {
			continue
		}
		if client == "" {
			client = fs[1]
		}
		id, err := strconv.ParseUint(fs[2], 10, 32)
		if err != nil {
			continue
		}
		data, err := hex.DecodeString(fs[4])
		if err != nil {
			return nil, err
		}
		out = append(out, dumped{ms: fs[0], server: fs[1] != client, id: uint32(id), payload: data})
	}
	return out, sc.Err()
}

// unmarshal decodes a server packet with gophertunnel, reporting a panic as an error.
func unmarshal(d dumped) (pk packet.Packet, left int, err error) {
	mk, ok := packet.NewServerPool()[d.id]
	if !ok {
		return nil, 0, fmt.Errorf("unknown packet id")
	}
	pk = mk()
	defer func() {
		if r := recover(); r != nil {
			err = fmt.Errorf("decode panic: %v", r)
		}
	}()
	buf := bytes.NewReader(d.payload)
	pk.Marshal(protocol.NewReader(buf, 0, false))
	return pk, buf.Len(), nil
}

// decode prints what gophertunnel reads in each server packet of a DUMP file, optionally
// only those with the given comma-separated ids. MAX=<n> cuts each line (default 2000).
func decode(path, ids string) error {
	list, err := readDump(path)
	if err != nil {
		return err
	}
	only := map[uint32]bool{}
	for _, s := range strings.Split(ids, ",") {
		if n, err := strconv.ParseUint(s, 10, 32); err == nil {
			only[uint32(n)] = true
		}
	}
	limit := 2000
	if n, err := strconv.Atoi(os.Getenv("MAX")); err == nil {
		limit = n
	}
	for _, d := range list {
		if !d.server || (len(only) > 0 && !only[d.id]) {
			continue
		}
		pk, left, err := unmarshal(d)
		if err != nil {
			fmt.Printf("%s %d: %v (%d bytes)\n", d.ms, d.id, err, len(d.payload))
			continue
		}
		s := fmt.Sprintf("%+v", pk)
		if len(s) > limit {
			s = s[:limit] + "..."
		}
		extra := ""
		if left > 0 {
			extra = fmt.Sprintf(" [%d bytes left over]", left)
		}
		fmt.Printf("%s %d %T (%d bytes)%s: %s\n", d.ms, d.id, pk, len(d.payload), extra, s)
	}
	return nil
}

// roundtrip decodes the first three server packets of each kind in a DUMP file, encodes them
// again and reports the ones gophertunnel cannot read whole or writes back differently: a
// field Flint encodes another way than the protocol does. Map-backed fields (NBT, actor
// metadata) come back in another order without being wrong.
func roundtrip(path string) error {
	list, err := readDump(path)
	if err != nil {
		return err
	}
	seen := map[uint32]int{}
	bad := 0
	for _, d := range list {
		if !d.server {
			continue
		}
		if seen[d.id]++; seen[d.id] > 3 {
			continue
		}
		pk, left, err := unmarshal(d)
		if err != nil {
			fmt.Printf("%d: %v (%d bytes)\n", d.id, err, len(d.payload))
			bad++
			continue
		}
		name := fmt.Sprintf("%T", pk)
		if left > 0 {
			fmt.Printf("%d %s: %d bytes left over\n", d.id, name, left)
			bad++
		}
		var out bytes.Buffer
		pk.Marshal(protocol.NewWriter(&out, 0))
		if b := out.Bytes(); !bytes.Equal(b, d.payload) {
			i := 0
			for i < len(b) && i < len(d.payload) && b[i] == d.payload[i] {
				i++
			}
			lo := max(0, i-8)
			fmt.Printf("%d %s: %d bytes re-encoded as %d; first difference at %d: sent %x | gophertunnel %x\n",
				d.id, name, len(d.payload), len(b), i, d.payload[lo:min(len(d.payload), i+16)], b[lo:min(len(b), i+16)])
			bad++
		}
	}
	fmt.Printf("roundtrip: %d packet kinds, %d findings\n", len(seen), bad)
	return nil
}
