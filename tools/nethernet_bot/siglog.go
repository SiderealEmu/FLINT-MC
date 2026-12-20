package main

import (
	"context"
	"fmt"
	"os"

	"github.com/df-mc/go-nethernet"
)

// logSignaling prints every signal sent and received when NN_SIGLOG is set.
type logSignaling struct{ nethernet.Signaling }

func (l logSignaling) Signal(ctx context.Context, s *nethernet.Signal) error {
	fmt.Fprintf(os.Stderr, ">>> SEND %s %d\n%s\n", s.Type, s.ConnectionID, s.Data)
	return l.Signaling.Signal(ctx, s)
}

func (l logSignaling) Notify(n nethernet.Notifier) func() {
	return l.Signaling.Notify(logNotifier{n})
}

type logNotifier struct{ nethernet.Notifier }

func (l logNotifier) NotifySignal(s *nethernet.Signal) bool {
	fmt.Fprintf(os.Stderr, "<<< RECV %s %d\n%s\n", s.Type, s.ConnectionID, s.Data)
	return l.Notifier.NotifySignal(s)
}

func wrap(s nethernet.Signaling) nethernet.Signaling {
	if os.Getenv("NN_SIGLOG") == "" {
		return s
	}
	return logSignaling{s}
}
