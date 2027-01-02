package main

import (
	"bytes"
	"fmt"
	"os"
	"strconv"
	"time"
)

// lineLag is how long everything takes on its way, in each direction: `LAG=75` (milliseconds)
// puts every player that far away from the server.
var lineLag = func() time.Duration {
	ms, _ := strconv.Atoi(os.Getenv("LAG"))
	return time.Duration(ms) * time.Millisecond
}()

// slowGame is how long the game takes to answer once it has the question, in a player's `after` first moments
// and later: `SLOWGAME=700/12` is 700 milliseconds from the twelfth second on, as with many things to
// draw, while the line stays as good as it is.
func slowGame(after time.Duration) time.Duration {
	var ms, from int
	fmt.Sscanf(os.Getenv("SLOWGAME"), "%d/%d", &ms, &from)
	if after < time.Duration(from)*time.Second {
		return 0
	}
	return time.Duration(ms) * time.Millisecond
}

// late is a batch on its way.
type late struct {
	due  time.Time
	data []byte
	err  error
}

// lagging holds back what goes over a connection, both ways, in order.
type lagging struct {
	in, out chan late
}

func newLagging(n *countingConn) *lagging {
	l := &lagging{in: make(chan late, 4096), out: make(chan late, 4096)}
	go func() {
		for {
			batch, err := n.Conn.ReadPacket()
			l.in <- late{time.Now().Add(lineLag), bytes.Clone(batch), err}
			if err != nil {
				return
			}
		}
	}()
	go func() {
		for {
			select {
			case p := <-l.out:
				time.Sleep(time.Until(p.due))
				if _, err := n.Conn.Write(p.data); err != nil {
					return
				}
			case <-n.Conn.Context().Done():
				return
			}
		}
	}()
	return l
}

// receive is the next batch, once it has arrived.
func (n *countingConn) receive() ([]byte, error) {
	if n.lag == nil {
		return n.Conn.ReadPacket()
	}
	p := <-n.lag.in
	time.Sleep(time.Until(p.due))
	return p.data, p.err
}

func (n *countingConn) Write(b []byte) (int, error) {
	if n.lag == nil {
		return n.Conn.Write(b)
	}
	select {
	case n.lag.out <- late{due: time.Now().Add(lineLag), data: bytes.Clone(b)}:
	case <-n.Conn.Context().Done():
	}
	return len(b), nil
}
