package flint

import (
	"fmt"
	"math"
	"strings"
)

var words = map[string]func(detail string, about *Player) string{}

// AddWord adds a word that every plugin and the server's owner can write into their texts, in braces. Its
// name is the plugin's id, a dot, and a name; the description is for owners who look for words. `say` is
// what stands there then, "" for nothing: `detail` is what stood behind a colon ({bank.richest:3}), and
// `about` the player the text is about, or nil. It is called from Enable on.
func AddWord(name, description string, say func(detail string, about *Player) string) {
	RegisterWord(WordSpec{Name: name, Description: description})
	words[name] = say
}

func innerOnWord(word, detail string, about *Player) *string {
	say := words[word]
	if say == nil {
		return nil
	}
	said := ""
	guarded("the word "+word, func() { said = say(detail, about) })
	if said == "" {
		return nil
	}
	return &said
}

// Fill fills in the words in braces of a text: the game's, other plugins' and this one's own. Those nobody
// knows stay as they are.
//
//	flint.Fill("Hello {player}, you have {bank.balance|no} coins", player)
//
// Fill in only what an owner or a plugin wrote, never what a player typed: they could ask about others that way.
func Fill(text string, about *Player) string {
	var out strings.Builder
	rest := func(text string) {
		if strings.Contains(text, "{") {
			var who Being
			if about != nil {
				who = *about
			}
			text = FillIn(text, who)
		}
		out.WriteString(text)
	}
	done := 0
	for from := 0; from < len(text); from++ {
		if text[from] != '{' {
			continue
		}
		// (The last brace before the end is where a word may begin.)
		length := strings.IndexAny(text[from+1:], "{}")
		if length < 0 {
			break
		}
		end := from + 1 + length
		if text[end] == '{' {
			continue
		}
		name, otherwise, _ := strings.Cut(text[from+1:end], "|")
		name, detail, _ := strings.Cut(name, ":")
		if words[name] == nil {
			continue
		}
		rest(text[done:from])
		if said := innerOnWord(name, detail, about); said != nil {
			out.WriteString(*said)
		} else {
			out.WriteString(otherwise)
		}
		done = end + 1
	}
	rest(text[done:])
	return out.String()
}

// Gradient is a text whose letters go from one colour to the next, each a number such as 0xff8800:
//
//	flint.Gradient("Welcome", 0xff0000, 0xffff00)
//
// (A single colour is a code: `"§#ff8800Hello"`. Bedrock players see the nearest of the colours they have.)
func Gradient(text string, colors ...uint32) string {
	letters := []rune(text)
	if len(colors) == 0 || len(letters) == 0 {
		return text
	}
	step := float64(len(colors)-1) / float64(max(1, len(letters)-1))
	var out strings.Builder
	for i, letter := range letters {
		if letter != ' ' {
			whole, part := math.Modf(float64(i) * step)
			from := colors[min(int(whole), len(colors)-1)]
			to := colors[min(int(whole)+1, len(colors)-1)]
			mixed := func(shift int) int {
				a, b := float64(from>>shift&255), float64(to>>shift&255)
				return int(math.Round(a + (b-a)*part))
			}
			fmt.Fprintf(&out, "§#%02x%02x%02x", mixed(16), mixed(8), mixed(0))
		}
		out.WriteRune(letter)
	}
	return out.String()
}

// ----- the log -----

// Info writes into the server's log.
func Info(values ...any) { Log(LogLevelInfo, fmt.Sprint(values...)) }

// Warn writes a warning into the server's log.
func Warn(values ...any) { Log(LogLevelWarn, fmt.Sprint(values...)) }

// Error writes an error into the server's log.
func Error(values ...any) { Log(LogLevelError, fmt.Sprint(values...)) }

// Debug writes what is only shown if the server's owner asks for it.
func Debug(values ...any) { Log(LogLevelDebug, fmt.Sprint(values...)) }

// ----- work on other cores -----

var jobs = map[string]func(input []byte) ([]byte, error){}

// OnJob says how a job is done: long work, on another core than the game's (RunJob). It is called in an
// `init` of the plugin, as a job is done by a fresh copy of the plugin, which knows only what that says.
//
//	flint.OnJob("primes", func(input []byte) ([]byte, error) { ... })
func OnJob(name string, do func(input []byte) ([]byte, error)) { jobs[name] = do }

func innerRunJob(name string, input []byte) (end JobEnd) {
	do := jobs[name]
	if do == nil {
		return JobEndUnhandled
	}
	defer func() {
		if e := recover(); e != nil {
			end = JobEndFailed(fmt.Sprint(e) + trace())
		}
	}()
	made, err := do(input)
	if err != nil {
		return JobEndFailed(err.Error())
	}
	return JobEndDone(made)
}
