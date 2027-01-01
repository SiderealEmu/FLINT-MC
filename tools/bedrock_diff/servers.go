package main

import (
	"bufio"
	"bytes"
	"encoding/binary"
	"errors"
	"fmt"
	"github.com/sandertv/gophertunnel/minecraft/nbt"
	"io"
	"net"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"syscall"
	"time"
)

// Server is a server under test that the harness started: Flint, or Mojang's Bedrock
// Dedicated Server as the reference. Both take vanilla commands on stdin.
type Server struct {
	Kind string // "flint" or "bds"
	Dir  string
	URL  string
	cmd  *exec.Cmd
	in   io.WriteCloser

	mu    sync.Mutex
	lines []string
}

// localIP is the address clients on this machine use: WebRTC stacks do not pair loopback
// candidates, so the machine's own network address is used where there is one.
func localIP() string {
	addrs, _ := net.InterfaceAddrs()
	for _, a := range addrs {
		if n, ok := a.(*net.IPNet); ok && !n.IP.IsLoopback() && n.IP.To4() != nil {
			return n.IP.String()
		}
	}
	return "127.0.0.1"
}

func (s *Server) start(bin string, args ...string) error {
	s.cmd = exec.Command(bin, args...)
	s.cmd.Dir = s.Dir
	s.cmd.Env = append(os.Environ(), "LD_LIBRARY_PATH=.")
	// Own process group, and killed with the harness, so that a server never outlives a run.
	s.cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true, Pdeathsig: syscall.SIGKILL}
	var err error
	if s.in, err = s.cmd.StdinPipe(); err != nil {
		return err
	}
	out, err := s.cmd.StdoutPipe()
	if err != nil {
		return err
	}
	s.cmd.Stderr = s.cmd.Stdout
	logf, err := os.Create(filepath.Join(s.Dir, "server-output.txt"))
	if err != nil {
		return err
	}
	if err := s.cmd.Start(); err != nil {
		return err
	}
	go func() {
		defer logf.Close()
		sc := bufio.NewScanner(out)
		sc.Buffer(make([]byte, 1<<20), 1<<20)
		for sc.Scan() {
			fmt.Fprintln(logf, sc.Text())
			s.mu.Lock()
			s.lines = append(s.lines, sc.Text())
			s.mu.Unlock()
		}
	}()
	return nil
}

// WaitLog waits until the server has printed a line containing text.
func (s *Server) WaitLog(text string, timeout time.Duration) error {
	deadline := time.Now().Add(timeout)
	for time.Now().Before(deadline) {
		if s.Logged(text) {
			return nil
		}
		if s.cmd.ProcessState != nil {
			break
		}
		time.Sleep(50 * time.Millisecond)
	}
	return fmt.Errorf("%s did not print %q within %v; last output:\n%s", s.Kind, text, timeout, s.Tail(15))
}

// Logged reports whether the server has printed a line containing text.
func (s *Server) Logged(text string) bool {
	s.mu.Lock()
	defer s.mu.Unlock()
	for _, l := range s.lines {
		if strings.Contains(l, text) {
			return true
		}
	}
	return false
}

// Tail returns the server's last n output lines.
func (s *Server) Tail(n int) string {
	s.mu.Lock()
	defer s.mu.Unlock()
	from := len(s.lines) - n
	if from < 0 {
		from = 0
	}
	return strings.Join(s.lines[from:], "\n")
}

// Console runs a command on the server's console.
func (s *Server) Console(format string, a ...any) {
	fmt.Fprintf(s.in, format+"\n", a...)
}

// Stop shuts the server down.
func (s *Server) Stop() {
	if s.cmd == nil || s.cmd.Process == nil {
		return
	}
	s.Console("stop")
	done := make(chan struct{})
	go func() { _ = s.cmd.Wait(); close(done) }()
	select {
	case <-done:
	case <-time.After(10 * time.Second):
		_ = syscall.Kill(-s.cmd.Process.Pid, syscall.SIGKILL)
		<-done
	}
}

// freePorts returns the first port at or after base from which n ports in a row are unused.
// A port a server of an earlier run used can stay unusable for a minute (connections in
// TIME_WAIT), and a server left running would otherwise get the new run's players.
func freePorts(base, n int) int {
	for ; base < 65000; base += 10 {
		ok := true
		for p := base; p < base+n && ok; p++ {
			l, err := net.Listen("tcp", fmt.Sprintf(":%d", p))
			if err != nil {
				ok = false
				break
			}
			l.Close()
			u, err := net.ListenPacket("udp", fmt.Sprintf(":%d", p))
			if err != nil {
				ok = false
				break
			}
			u.Close()
		}
		if ok {
			return base
		}
	}
	return base
}

// Land is a world folder Flint starts with a copy of, in place of flat land.
var Land string

// StartFlint starts Flint in dir with a fresh superflat survival world, or with a copy of Land.
func StartFlint(bin, dir string, port int) (*Server, error) {

	bin, err := filepath.Abs(bin)
	if err != nil {
		return nil, err
	}
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return nil, err
	}
	cfg := fmt.Sprintf(`online_mode = false
fit_to_machine = false
level_type = "flat"
generate_structures = false
gamemode = "survival"
difficulty = "easy"
view_distance = 8
spawn_protection = 0
pause_when_empty_seconds = 0
plain_buried_rock = %t

[java]
bind = "127.0.0.1:%d"

[bedrock]
bind = "0.0.0.0:%d"
lan_visibility = false
client_cache = %t
`, os.Getenv("BEDROCK_DIFF_BURY") != "off", port+1, port, os.Getenv("BEDROCK_DIFF_CLIENT_CACHE") != "off")
	// More settings for a run, such as "[combat]\nrules = \"bedrock\"" for the pvp scenarios.
	more := os.Getenv("BEDROCK_DIFF_FLINT_CONFIG")
	// Mojang's server has no resource pack to compare Java's look with: it is on only where a
	// run asks for it (the look scenario).
	if !strings.Contains(more, "[looks]") {
		cfg += "\n[looks]\nstyle = \"off\"\n\n"
	}
	// Mojang's server also takes hits from 6 blocks away, which no game sends: the scripts try
	// them, so the anti-cheat only watches fights. How the scripts move and dig it does check.
	if !strings.Contains(more, "[anticheat]") {
		cfg += "\n[anticheat]\ncombat = \"watch\"\nbedrock = \"correct\"\n\n"
	}
	cfg += more + "\n"
	if v := os.Getenv("BEDROCK_DIFF_VIEW"); v != "" {
		cfg = strings.Replace(cfg, "view_distance = 8", "view_distance = "+v, 1)
	}
	if Land != "" {
		if err := os.CopyFS(filepath.Join(dir, "world"), os.DirFS(Land)); err != nil {
			return nil, err
		}
	}
	if Land != "" || natural() {
		cfg = strings.Replace(cfg, "level_type = \"flat\"\ngenerate_structures = false", "level_type = \"normal\"", 1)
	}
	if err := os.WriteFile(filepath.Join(dir, "flint.toml"), []byte(cfg), 0o644); err != nil {
		return nil, err
	}
	s := &Server{Kind: "flint", Dir: dir, URL: fmt.Sprintf("http://%s:%d", localIP(), port)}
	if err := s.start(bin, "flint.toml"); err != nil {
		return nil, err
	}
	if err := s.WaitLog("Flint ready", 120*time.Second); err != nil {
		s.Stop()
		return nil, err
	}
	return s, nil
}

// natural says that the land is to be natural, not flat: NATURAL=1.
func natural() bool { return os.Getenv("NATURAL") != "" }

func landType() string {
	if natural() {
		return "DEFAULT"
	}
	return "FLAT"
}

// StartBDS starts Mojang's Bedrock Dedicated Server (unpacked in bdsDir) in dir with a fresh
// flat survival world. Nothing of Mojang's is copied: dir links to the files in bdsDir.
func StartBDS(bdsDir, dir string, port int) (*Server, error) {

	bdsDir, err := filepath.Abs(bdsDir)
	if err != nil {
		return nil, err
	}
	if _, err := os.Stat(filepath.Join(bdsDir, "bedrock_server")); err != nil {
		return nil, fmt.Errorf("no bedrock_server in %s (run fetch_bds.sh first): %w", bdsDir, err)
	}
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return nil, err
	}
	entries, err := os.ReadDir(bdsDir)
	if err != nil {
		return nil, err
	}
	skip := map[string]bool{"worlds": true, "server.properties": true, "allowlist.json": true, "permissions.json": true}
	for _, e := range entries {
		if skip[e.Name()] || strings.HasSuffix(e.Name(), ".log") || strings.HasSuffix(e.Name(), ".txt") {
			continue
		}
		link := filepath.Join(dir, e.Name())
		_ = os.Remove(link)
		if err := os.Symlink(filepath.Join(bdsDir, e.Name()), link); err != nil {
			return nil, err
		}
	}
	props := fmt.Sprintf(`server-name=Reference
gamemode=survival
force-gamemode=false
difficulty=easy
allow-cheats=true
max-players=10
online-mode=false
allow-list=false
server-port=%d
server-portv6=%d
enable-lan-visibility=false
view-distance=8
tick-distance=4
player-idle-timeout=0
max-threads=4
level-name=diff
level-seed=1
level-type=%s
default-player-permission-level=member
texturepack-required=false
content-log-file-enabled=false
content-log-console-output-enabled=true
compression-threshold=1
compression-algorithm=zlib
server-authoritative-movement-strict=false
server-authoritative-dismount-strict=false
server-authoritative-entity-interactions-strict=false
player-position-acceptance-threshold=0.5
player-movement-action-direction-threshold=0.85
server-authoritative-block-breaking-pick-range-scalar=1.5
chat-restriction=None
disable-player-interaction=false
client-side-chunk-generation-enabled=true
block-network-ids-are-hashes=true
disable-persona=false
disable-custom-skins=false
server-build-radius-ratio=Disabled
emit-server-telemetry=false
`, port, port+1, landType())
	for name, body := range map[string]string{"server.properties": props, "allowlist.json": "[]", "permissions.json": "[]"} {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(body), 0o644); err != nil {
			return nil, err
		}
	}
	s := &Server{Kind: "bds", Dir: dir, URL: fmt.Sprintf("http://%s:%d", localIP(), port)}
	if err := s.start(filepath.Join(dir, "bedrock_server")); err != nil {
		return nil, err
	}
	if err := s.WaitLog("Server started.", 180*time.Second); err != nil {
		s.Stop()
		return nil, err
	}
	// EXPERIMENTS=offhand_parity turns experiments of the game on, by their names with commas
	// between (only a world that is there can be changed).
	if names := os.Getenv("EXPERIMENTS"); names != "" {
		s.Stop()
		if err := experiments(filepath.Join(dir, "worlds", "diff"), strings.Split(names, ",")); err != nil {
			return nil, err
		}
		s = &Server{Kind: "bds", Dir: dir, URL: s.URL}
		if err := s.start(filepath.Join(dir, "bedrock_server")); err != nil {
			return nil, err
		}
		if err := s.WaitLog("Server started.", 180*time.Second); err != nil {
			s.Stop()
			return nil, err
		}
	}
	// FLAT_BIOME=6 makes the flat land another biome than plains, by its number (its settings can
	// only be changed in a world that is there).
	if biome := os.Getenv("FLAT_BIOME"); biome != "" {
		s.Stop()
		if err := flatBiome(filepath.Join(dir, "worlds", "diff"), biome); err != nil {
			return nil, err
		}
		s = &Server{Kind: "bds", Dir: dir, URL: s.URL}
		if err := s.start(filepath.Join(dir, "bedrock_server")); err != nil {
			return nil, err
		}
		if err := s.WaitLog("Server started.", 180*time.Second); err != nil {
			s.Stop()
			return nil, err
		}
	}
	return s, nil
}

// flatBiome changes the biome of a flat world Mojang's server made, and forgets its chunks.
func flatBiome(world, biome string) error {
	path := filepath.Join(world, "level.dat")
	raw, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	const was = `{"biome_id":1,`
	at := bytes.Index(raw, []byte(was))
	if at < 10 {
		return errors.New("level.dat has no flat world settings")
	}
	is := `{"biome_id":` + biome + `,`
	more := len(is) - len(was)
	out := append(append(append([]byte{}, raw[:at]...), is...), raw[at+len(was):]...)
	binary.LittleEndian.PutUint16(out[at-2:], binary.LittleEndian.Uint16(out[at-2:])+uint16(more))
	binary.LittleEndian.PutUint32(out[4:], uint32(len(out)-8))
	if err := os.WriteFile(path, out, 0o644); err != nil {
		return err
	}
	return os.RemoveAll(filepath.Join(world, "db"))
}

// experiments turns experiments on in a world Mojang's server made.
func experiments(world string, names []string) error {
	path := filepath.Join(world, "level.dat")
	raw, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	if len(raw) < 8 {
		return errors.New("level.dat is too short")
	}
	var level map[string]any
	if err := nbt.UnmarshalEncoding(raw[8:], &level, nbt.LittleEndian); err != nil {
		return err
	}
	on := map[string]any{"experiments_ever_used": uint8(1), "saved_with_toggled_experiments": uint8(1)}
	for _, n := range names {
		on[n] = uint8(1)
	}
	level["experiments"] = on
	body, err := nbt.MarshalEncoding(level, nbt.LittleEndian)
	if err != nil {
		return err
	}
	out := append([]byte{}, raw[:4]...)
	out = binary.LittleEndian.AppendUint32(out, uint32(len(body)))
	return os.WriteFile(path, append(out, body...), 0o644)
}
