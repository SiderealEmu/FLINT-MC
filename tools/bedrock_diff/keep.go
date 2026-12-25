package main

import (
	"bytes"
	"maps"
	"slices"
	"sync"
	"time"

	"github.com/cespare/xxhash/v2"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Keep is the land a player's device has kept from earlier: the game's client blob cache. A
// server names the parts of a chunk by the hash of their bytes and only sends those that the
// client says it lacks.
type Keep struct {
	mu    sync.Mutex
	parts map[uint64][]byte
	// Late is how long the client takes to say what it lacks, Mute that it never does.
	Late time.Duration
	Mute bool
	// Once: a part that it lacks is not named again for another chunk while it is on its way.
	Once  bool
	asked map[uint64]bool
	// What the servers did so far.
	Named, Lacked, Got, Bytes, Twice, Unasked int
	Answers                                   int
}

func NewKeep() *Keep { return &Keep{parts: map[uint64][]byte{}, asked: map[uint64]bool{}} }

// Keeps are those of the players of this name. Who has none tells the server so.
var Keeps = map[string]*Keep{}

// landing is a packet with land that waits for parts the client lacks.
type landing struct {
	needs map[uint64]bool
	chunk *packet.LevelChunk
	subs  *packet.SubChunk
	cols  map[[2]int32]bool
}

// named takes the packet if it only names its land. False: it is as ever.
func (w *World) named(c *Client, l *landing, hashes []uint64) {
	k := w.keep
	k.mu.Lock()
	defer k.mu.Unlock()
	l.needs = map[uint64]bool{}
	st := &packet.ClientCacheBlobStatus{}
	seen := map[uint64]bool{}
	for _, h := range hashes {
		if seen[h] {
			continue
		}
		seen[h] = true
		k.Named++
		if _, ok := k.parts[h]; ok {
			st.HitHashes = append(st.HitHashes, h)
		} else {
			k.Lacked++
			if !k.asked[h] {
				st.MissHashes = append(st.MissHashes, h)
			}
			if k.Once {
				k.asked[h] = true
			}
			l.needs[h] = true
		}
	}
	if !k.Mute && len(st.MissHashes)+len(st.HitHashes) > 0 {
		late := k.Late
		go func() {
			time.Sleep(late)
			// (Mojang's server names land before the client has joined.)
			<-c.up
			c.Send(st)
		}()
	}
	if l.chunk != nil {
		// A chunk that is sent again takes the place of the one before.
		w.landing = slices.DeleteFunc(w.landing, func(o *landing) bool { return maps.Equal(o.cols, l.cols) })
	}
	w.landing = append(w.landing, l)
	w.settle(c)
}

// lacks says whether land of the chunk has been named and is not there yet.
func (w *World) lacks(x, z int) bool {
	for _, l := range w.landing {
		if l.cols[[2]int32{int32(x >> 4), int32(z >> 4)}] {
			return true
		}
	}
	return false
}

// settle takes in the land all parts of which are there. Called with the Keep's lock held.
func (w *World) settle(c *Client) {
	k := w.keep
	wait := w.landing[:0:0]
	for _, l := range slices.Clone(w.landing) {
		for h := range l.needs {
			if _, ok := k.parts[h]; ok {
				delete(l.needs, h)
			}
		}
		if len(l.needs) > 0 {
			wait = append(wait, l)
			continue
		}
		if pk := l.chunk; pk != nil {
			whole := *pk
			whole.CacheEnabled = false
			var all []byte
			for _, h := range pk.BlobHashes {
				all = append(all, k.parts[h]...)
			}
			whole.RawPayload = append(all, pk.RawPayload...)
			w.onLevelChunk(c, &whole)
		}
		if pk := l.subs; pk != nil {
			whole := *pk
			whole.CacheEnabled = false
			whole.SubChunkEntries = append([]protocol.SubChunkEntry(nil), pk.SubChunkEntries...)
			for i, e := range whole.SubChunkEntries {
				if h, ok := e.BlobHash.Value(); ok && h != 0 {
					rest, _ := e.RawPayload.Value()
					whole.SubChunkEntries[i].RawPayload = protocol.Option(append(bytes.Clone(k.parts[h]), rest...))
				}
			}
			w.onSubChunk(c, &whole)
		}
	}
	w.landing = wait
}

// onParts keeps what the server sent of what the client lacked.
func (w *World) onParts(c *Client, pk *packet.ClientCacheMissResponse) {
	k := w.keep
	if k == nil {
		w.problem("ClientCacheMissResponse although the client keeps no land")
		return
	}
	k.mu.Lock()
	defer k.mu.Unlock()
	k.Answers++
	for _, b := range pk.Blobs {
		if h := xxhash.Sum64(b.Payload); h != b.Hash {
			w.problem("a part named %x has the hash %x", b.Hash, h)
		}
		k.Got++
		k.Bytes += len(b.Payload)
		if _, ok := k.parts[b.Hash]; ok {
			k.Twice++
		}
		asked := false
		for _, l := range w.landing {
			asked = asked || l.needs[b.Hash]
		}
		if !asked {
			k.Unasked++
		}
		k.parts[b.Hash] = bytes.Clone(b.Payload)
		delete(k.asked, b.Hash)
	}
	w.settle(c)
}
