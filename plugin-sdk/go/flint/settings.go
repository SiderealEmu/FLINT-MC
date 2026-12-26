package flint

import (
	"fmt"
	"strconv"
	"strings"
	"time"
)

// SettingOf is something about the plugin that the server's owner can set. A variable of the plugin holds
// it, and asks for it whenever it matters, as what the owner changes counts at once:
//
//	var (
//		welcome = flint.SettingToggle("welcome", true, "Greet players who join.")
//		most    = flint.SettingWhole("homes.most", 3, 1, 20, "How many homes a player may have.")
//	)
//
//	if welcome.Get() { ... }
//
// `homes.most` is `most` in the table `[homes]` of the file. Flint writes plugins/<id>/config.toml, checks
// what is put there, and lets operators change it in the game (/plugins settings <id>); OnSettingsChange
// tells of it. The settings are there from Enable and Content on, also in jobs.
type SettingOf[T any] struct {
	name  string
	read  func(SettingValue) (T, bool)
	value func(T) SettingValue
}

// (What Register's plugin has besides those of its Info.)
var settings []Setting

func setting[T any](name string, takes SettingTakes, about string, read func(SettingValue) (T, bool), value func(T) SettingValue) SettingOf[T] {
	settings = append(settings, Setting{Name: name, About: about, Takes: takes})
	return SettingOf[T]{name, read, value}
}

// Get is what it is now.
func (s SettingOf[T]) Get() T {
	if s.read == nil {
		panic("flint: a setting that no function such as SettingToggle made")
	}
	now := GetSetting(s.name)
	if now == nil {
		panic("flint: there is no setting " + s.name + " yet (settings are there from Enable on)")
	}
	value, ok := s.read(now)
	if !ok {
		panic(fmt.Sprintf("flint: the setting %s is a %T", s.name, now))
	}
	return value
}

// Set changes it, in the owner's file, too. It is an error if it cannot be that.
func (s SettingOf[T]) Set(value T) error { return SetSetting(s.name, s.value(value)) }

// Name is what the owner calls it.
func (s SettingOf[T]) Name() string { return s.name }

// SettingToggle is on or off.
func SettingToggle(name string, initial bool, about string) SettingOf[bool] {
	return setting(name, SettingTakesToggle(initial), about, func(v SettingValue) (bool, bool) {
		own, ok := v.(SettingValueToggle)
		return bool(own), ok
	}, func(v bool) SettingValue { return SettingValueToggle(v) })
}

// SettingWhole is a number without a point, from least to most.
func SettingWhole(name string, initial, least, most int, about string) SettingOf[int] {
	takes := WholeSetting{Initial: int64(initial), Least: Some(int64(least)), Most: Some(int64(most))}
	return setting(name, takes, about, func(v SettingValue) (int, bool) {
		own, ok := v.(SettingValueWhole)
		return int(own), ok
	}, func(v int) SettingValue { return SettingValueWhole(v) })
}

// SettingNumber is a number from least to most.
func SettingNumber(name string, initial, least, most float64, about string) SettingOf[float64] {
	return setting(name, NumberSetting{Initial: initial, Least: &least, Most: &most}, about, func(v SettingValue) (float64, bool) {
		own, ok := v.(SettingValueNumber)
		return float64(own), ok
	}, func(v float64) SettingValue { return SettingValueNumber(v) })
}

func readText(v SettingValue) (string, bool) {
	own, ok := v.(SettingValueText)
	return string(own), ok
}

func asText(v string) SettingValue { return SettingValueText(v) }

// SettingText is a text.
func SettingText(name, initial, about string) SettingOf[string] {
	return setting(name, SettingTakesText(initial), about, readText, asText)
}

// SettingSecret is a password or a token: a text that neither the game nor the log shows. It is empty at first.
func SettingSecret(name, about string) SettingOf[string] {
	own := SettingText(name, "", about)
	settings[len(settings)-1].Secret = true
	return own
}

// SettingChoice is one of these words, the first unless the owner says another.
func SettingChoice(name, about string, options ...string) SettingOf[string] {
	return setting(name, ChoiceSetting{Initial: options[0], Options: options}, about, readText, asText)
}

// SettingTime is a length of time in ticks, 20 a second. The owner writes `30s`, `10m`, `1h 30m` or `7d`, and
// so does the initial one here.
func SettingTime(name, initial, about string) SettingOf[uint32] {
	ticks, err := ticksOf(initial)
	if err != nil {
		panic("flint: the setting " + name + ": " + err.Error())
	}
	return setting(name, SettingTakesTime(ticks), about, func(v SettingValue) (uint32, bool) {
		own, ok := v.(SettingValueTime)
		return uint32(own), ok
	}, func(v uint32) SettingValue { return SettingValueTime(v) })
}

// SettingTexts is a list of texts.
func SettingTexts(name string, initial []string, about string) SettingOf[[]string] {
	return setting(name, SettingTakesTexts(initial), about, func(v SettingValue) ([]string, bool) {
		own, ok := v.(SettingValueTexts)
		return own, ok
	}, func(v []string) SettingValue { return SettingValueTexts(v) })
}

// SettingNumbers is names with a number each, such as prices of items, in the order of the owner's file.
func SettingNumbers(name string, initial []Pair[string, float64], about string) SettingOf[[]Pair[string, float64]] {
	return setting(name, SettingTakesNumbers(initial), about, func(v SettingValue) ([]Pair[string, float64], bool) {
		own, ok := v.(SettingValueNumbers)
		return own, ok
	}, func(v []Pair[string, float64]) SettingValue { return SettingValueNumbers(v) })
}

// SettingWords is names with a text each, such as servers and their addresses.
func SettingWords(name string, initial []Pair[string, string], about string) SettingOf[[]Pair[string, string]] {
	return setting(name, SettingTakesWords(initial), about, func(v SettingValue) ([]Pair[string, string], bool) {
		own, ok := v.(SettingValueWords)
		return own, ok
	}, func(v []Pair[string, string]) SettingValue { return SettingValueWords(v) })
}

// Ticks is how many ticks this length of time is, 20 a second.
func Ticks(length time.Duration) uint32 { return uint32(length / (time.Second / 20)) }

func ticksOf(length string) (uint32, error) {
	wrong := fmt.Errorf("%q is no time such as 30s, 10m or 1h 30m", length)
	rest, ticks := strings.ReplaceAll(length, " ", ""), 0.0
	if rest == "" {
		return 0, wrong
	}
	for rest != "" {
		n := len(rest) - len(strings.TrimLeft(rest, "0123456789."))
		number, err := strconv.ParseFloat(rest[:n], 64)
		if err != nil || n == len(rest) {
			return 0, wrong
		}
		unit := strings.IndexByte("tsmhdw", rest[n])
		if unit < 0 {
			return 0, wrong
		}
		ticks += number * []float64{1, 20, 1200, 72_000, 1_728_000, 12_096_000}[unit]
		rest = rest[n+1:]
	}
	return uint32(ticks + 0.5), nil
}
