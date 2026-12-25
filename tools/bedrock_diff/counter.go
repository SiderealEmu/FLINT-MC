package main

import (
	"bytes"
	"compress/flate"
	"context"
	"crypto/ecdsa"
	"encoding/binary"
	"fmt"
	"io"
	"net"
	"slices"
	"strings"

	"github.com/df-mc/go-nethernet"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// countingNet is NetherNet for a client of `load`. While its packets are only counted, they are
// counted right in the batches they come in: gophertunnel hands on one after the other, which is
// too slow for the thousands a tick that a busy machine makes, and a client that falls behind
// makes the server send less.
type countingNet struct {
	minecraft.NetherNet
	c *Client
}

func (n countingNet) wrap(conn net.Conn, err error) (net.Conn, error) {
	if nc, ok := conn.(*nethernet.Conn); ok && err == nil {
		wrapped := &countingConn{Conn: nc, c: n.c}
		if lineLag > 0 {
			wrapped.lag = newLagging(wrapped)
		}
		return wrapped, nil
	}
	return conn, err
}

func (n countingNet) DialContext(ctx context.Context, address string) (net.Conn, error) {
	return n.wrap(n.NetherNet.DialContext(ctx, address))
}

func (n countingNet) DialContextIdentity(ctx context.Context, address, token string, key *ecdsa.PrivateKey) (net.Conn, error) {
	return n.wrap(n.NetherNet.DialContextIdentity(ctx, address, token, key))
}

type countingConn struct {
	*nethernet.Conn
	c        *Client
	inflater io.ReadCloser
	plain    bytes.Buffer
	lag      *lagging
}

// ReadPacket passes on, while counting, only the packets the client has to do something about.
func (n *countingConn) ReadPacket() ([]byte, error) {
	for {
		batch, err := n.receive()
		n.c.packed.Add(int64(len(batch)))
		if err != nil || !n.c.raw.Load() {
			return batch, err
		}
		header := n.Conn.BatchHeader()
		body, ok := bytes.CutPrefix(batch, header)
		if !ok || len(body) == 0 {
			return batch, nil
		}
		n.c.rawPacked.Add(int64(len(batch)))
		n.c.rawBatches.Add(1)
		packets := body[1:]
		if body[0] == 0 {
			if n.inflater == nil {
				n.inflater = flate.NewReader(nil)
			}
			_ = n.inflater.(flate.Resetter).Reset(bytes.NewReader(packets), nil)
			n.plain.Reset()
			if _, err := n.plain.ReadFrom(n.inflater); err != nil {
				return nil, fmt.Errorf("a batch that does not unpack: %w", err)
			}
			packets = n.plain.Bytes()
		}
		pass := n.count(packets)
		if len(pass) > 0 {
			return append(append(bytes.Clone(header), 0xff), pass...), nil
		}
	}
}

func (n *countingConn) count(packets []byte) (pass []byte) {
	c := n.c
	c.mu.Lock()
	defer c.mu.Unlock()
	if c.rawKinds == nil {
		c.rawKinds = map[uint32][2]int64{}
	}
	mix := map[uint32]bool{}
	defer func() {
		if c.rawMixes == nil {
			c.rawMixes = map[string]int{}
		}
		names := []string{}
		for k := range mix {
			names = append(names, kindName(k))
		}
		slices.Sort(names)
		c.rawMixes[strings.Join(names, " + ")]++
	}()
	for len(packets) > 0 {
		size, a := binary.Uvarint(packets)
		if a <= 0 || size > uint64(len(packets)-a) {
			c.Disconnect = "a batch with half a packet"
			return
		}
		one := packets[a : a+int(size)]
		id, b := binary.Uvarint(one)
		kind := uint32(id) & 0x3ff
		if LoadLists {
			pass = append(pass, packets[:a+int(size)]...)
		}
		if kind == packet.IDDisconnect {
			pass = append(pass, packets[:a+int(size)]...)
		} else {
			k := c.rawKinds[kind]
			mix[kind] = true
			c.rawKinds[kind] = [2]int64{k[0] + 1, k[1] + int64(len(one)-b)}
			c.rawPackets.Add(1)
			c.rawBytes.Add(int64(len(one) - b))
		}
		packets = packets[a+int(size):]
	}
	return
}
