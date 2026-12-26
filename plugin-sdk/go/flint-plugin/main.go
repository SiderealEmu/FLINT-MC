// The tool that makes the file of a Flint plugin written in Go:
//
//	go tool flint-plugin build [folder] [--out file.wasm] [--watch]
package main

import (
	"errors"
	"fmt"
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strings"
	"time"
)

const (
	module = "github.com/SiderealEmu/FLINT-MC/plugin-sdk/go"
	usage  = `usage: go tool flint-plugin build [folder] [--out file.wasm] [--watch]   makes the plugin's file
       go tool flint-plugin generate                                     makes only the SDK's code from flint.wit, for editors`
)

func main() {
	if err := run(os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, "flint-plugin: "+err.Error())
		os.Exit(1)
	}
}

func run(args []string) error {
	if len(args) == 0 {
		return errors.New(usage)
	}
	switch args[0] {
	case "build":
		return build(args[1:])
	case "generate":
		sdk, err := sdkFolder(".")
		if err != nil {
			return err
		}
		_, err = generated(sdk)
		return err
	// For Flint's own tests: how each type lies in memory.
	case "layout":
		wit, defaults, err := texts(".")
		if err != nil {
			return err
		}
		a, err := readAPI(wit)
		if err != nil {
			return err
		}
		_, layout, err := generate(a, defaults)
		fmt.Print(layout)
		return err
	}
	return errors.New(usage)
}

func build(args []string) error {
	folder, out, watch := "", "", false
	for i := 0; i < len(args); i++ {
		own, value, given := strings.Cut(args[i], "=")
		switch {
		case args[i] == "--watch":
			watch = true
		case own == "--out" && given:
			out = value
		case args[i] == "--out" && i+1 < len(args):
			i++
			out = args[i]
		case strings.HasPrefix(args[i], "-") || folder != "":
			return errors.New(usage)
		default:
			folder = args[i]
		}
	}
	if folder == "" {
		folder = "."
	}
	if out == "" {
		full, err := filepath.Abs(folder)
		if err != nil {
			return err
		}
		out = filepath.Join(folder, filepath.Base(full)+".wasm")
	}
	if !watch {
		return once(folder, out)
	}
	fmt.Println("Building again after every change. Ctrl+C ends it.")
	for last := ""; ; time.Sleep(300 * time.Millisecond) {
		now := state(folder, out)
		if now == last {
			continue
		}
		last = now
		if err := once(folder, out); err != nil {
			fmt.Fprintln(os.Stderr, "flint-plugin: "+err.Error())
		}
	}
}

// state is when the files of the plugin were changed, those that are not made here.
func state(folder, out string) string {
	var all strings.Builder
	filepath.WalkDir(folder, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return nil
		}
		name := d.Name()
		if d.IsDir() {
			if path != folder && (strings.HasPrefix(name, ".") || name == "flint-plugin") {
				return filepath.SkipDir
			}
			return nil
		}
		if info, err := d.Info(); err == nil && filepath.Clean(path) != filepath.Clean(out) {
			fmt.Fprintln(&all, path, info.Size(), info.ModTime().UnixNano())
		}
		return nil
	})
	return all.String()
}

func once(folder, out string) error {
	from := time.Now()
	sdk, err := sdkFolder(folder)
	if err != nil {
		return err
	}
	wit, err := generated(sdk)
	if err != nil {
		return err
	}
	full, err := filepath.Abs(out)
	if err != nil {
		return err
	}
	if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
		return err
	}
	half := full + ".part"
	defer os.Remove(half)
	c := exec.Command("go", "build", "-buildmode=c-shared", "-trimpath", "-ldflags=-w", "-o", half, ".")
	c.Dir, c.Stdout, c.Stderr = folder, os.Stdout, os.Stderr
	c.Env = append(os.Environ(), "GOOS=wasip1", "GOARCH=wasm", "CGO_ENABLED=0")
	if err := c.Run(); err != nil {
		return errors.New("the plugin was not built")
	}
	made, err := os.ReadFile(half)
	if err != nil {
		return err
	}
	if made, err = fit(made); err != nil {
		return err
	}
	made = section(made, "flint-wit", []byte(bare(wit)))
	impact, err := impactOf(folder)
	if err != nil {
		return err
	}
	if impact != "" {
		made = section(made, "flint:impact", []byte(impact))
	}
	if err := os.WriteFile(half, made, 0o644); err != nil {
		return err
	}
	if err := os.Rename(half, full); err != nil {
		return err
	}
	fmt.Printf("%s (%.1f MB) in %.1f s\n", out, float64(len(made))/(1<<20), time.Since(from).Seconds())
	return nil
}

// sdkFolder is where this module lies for the plugin in a folder.
func sdkFolder(folder string) (string, error) {
	c := exec.Command("go", "list", "-m", "-f", "{{.Dir}}", module)
	c.Dir, c.Stderr = folder, os.Stderr
	out, err := c.Output()
	if err != nil {
		return "", fmt.Errorf("%s has no go.mod that names the SDK (`flint --new-plugin <folder> go` makes one)", folder)
	}
	return strings.TrimSpace(string(out)), nil
}

// texts is the plugin API and the defaults of its types. A copy of the SDK has them itself.
func texts(sdk string) (wit, defaults string, err error) {
	for _, places := range [][2]string{{"wit/flint.wit", "defaults.json"}, {"../wit/flint.wit", "../defaults.json"}} {
		var a, b []byte
		if a, err = os.ReadFile(filepath.Join(sdk, places[0])); err != nil {
			continue
		}
		if b, err = os.ReadFile(filepath.Join(sdk, places[1])); err == nil {
			return string(a), string(b), nil
		}
	}
	return "", "", err
}

// generated makes the code of the API anew where it is not the one of flint.wit.
func generated(sdk string) (wit string, err error) {
	wit, defaults, err := texts(sdk)
	if err != nil {
		return "", err
	}
	a, err := readAPI(wit)
	if err != nil {
		return "", err
	}
	files, _, err := generate(a, defaults)
	if err != nil {
		for name, text := range files {
			fmt.Fprintf(os.Stderr, "%s:\n%s\n", name, text)
		}
		return "", err
	}
	for name, text := range files {
		path := filepath.Join(sdk, "flint", name)
		if now, err := os.ReadFile(path); err == nil && string(now) == string(text) {
			continue
		}
		if err := os.WriteFile(path, text, 0o644); err != nil {
			return "", fmt.Errorf("the SDK's code cannot be made: %w (it needs a copy of its own, as `flint --new-plugin` makes it)", err)
		}
	}
	return wit, nil
}

var impact = regexp.MustCompile(`(?m)^//flint:impact +(\S+)`)

// impactOf is how much the plugin asks of a server, 1 to 10, as a line `//flint:impact 3` of its code says it.
func impactOf(folder string) (string, error) {
	files, err := filepath.Glob(filepath.Join(folder, "*.go"))
	if err != nil {
		return "", err
	}
	for _, name := range files {
		text, err := os.ReadFile(name)
		if err != nil {
			return "", err
		}
		if m := impact.FindSubmatch(text); m != nil {
			said := string(m[1])
			if n := len(said); !(n == 1 && said >= "1" && said <= "9" || said == "10") {
				return "", fmt.Errorf("%s: //flint:impact is a number from 1 to 10, not %s", name, said)
			}
			return said, nil
		}
	}
	return "", nil
}
