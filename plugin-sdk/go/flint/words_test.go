package flint

import (
	"errors"
	"testing"
)

func TestGradient(t *testing.T) {
	equal(t, Gradient("a bc", 0xff0000, 0x0000ff), "§#ff0000a §#5500aab§#0000ffc")
	equal(t, Gradient("abc", 0xff0000, 0x00ff00, 0x0000ff), "§#ff0000a§#00ff00b§#0000ffc")
	equal(t, Gradient("a", 0xff8800), "§#ff8800a")
}

func TestKindsOfErrors(t *testing.T) {
	var err error = ServerError{ErrorKindGone, "there is no player 5"}
	equal(t, errors.Is(err, ErrorKindGone), true)
	equal(t, errors.Is(err, ErrorKindOther), false)
	equal(t, errors.Is(Refused("Not now"), ErrorKindOther), true)
	equal(t, Refused("Not now").Error(), "Not now")
}

func TestWhoHears(t *testing.T) {
	equal(t, numbersOf(nil) == nil, true)
	equal(t, numbersOf([]Being{nil}) == nil, true)
	equal(t, numbersOf(Beings([]ID{})) == nil, false)
	equal(t, numbersOf(Beings([]ID{3, 4})), []int32{3, 4})
}
