package flint

import (
	"fmt"
	"slices"
)

// A task is a function that can wait while the game goes on. Only one thing runs at a time: a task
// goes on until it waits, and whatever sent it on goes on then.
type task struct {
	answer chan any
	waits  chan struct{}
}

var running *task

// Go begins a task. In it [Sleep], [AskForm], [Fetch], [RunJob], [FindNearest] and [ShownMenu.Click] can be used, which wait
// while the game goes on. What a command runs is in a task already.
//
//	flint.Go(func() {
//		for i := 3; i > 0; i-- {
//			player.SendMessage(fmt.Sprint(i))
//			flint.Sleep(20)
//		}
//	})
//
// After a wait the world has moved on, and a player may have left. Do not wait in other ways (such as
// time.Sleep, or a mutex): the whole game would stand still.
func Go(do func()) {
	t := &task{answer: make(chan any), waits: make(chan struct{})}
	go func() {
		<-t.answer
		defer func() {
			if e := recover(); e != nil {
				failed("a task", e)
			}
			t.waits <- struct{}{}
		}()
		do()
	}()
	t.goOn(nil)
}

func (t *task) goOn(with any) {
	before := running
	running = t
	t.answer <- with
	<-t.waits
	running = before
}

// ----- questions whose answers come in a later event -----

type kind uint8

const (
	ofTimers kind = iota
	ofForms
	ofWeb
	ofPlaces
	ofJobs
	ofMenus
)

type question struct {
	kind   kind
	number uint32
}

type asked struct {
	player ID
	task   *task
}

var waiting = map[question]asked{}

func canWait(what string) {
	if running == nil {
		panic(fmt.Sprintf("flint.%s waits, which only a task can: put it into flint.Go(func() { ... })", what))
	}
}

func waitFor(of question, player ID) any {
	t := running
	waiting[of] = asked{player, t}
	t.waits <- struct{}{}
	return <-t.answer
}

// heard says whether a task waited for this.
func heard(kind kind, number uint32, answer any) bool {
	of := question{kind, number}
	who, ok := waiting[of]
	if ok {
		delete(waiting, of)
		who.task.goOn(answer)
	}
	return ok
}

func outcomeOf(ok bool) Outcome {
	if ok {
		return OutcomeAllow
	}
	return OutcomeUnhandled
}

// Sleep waits so many ticks, 20 a second.
func Sleep(ticks uint32) {
	canWait("Sleep")
	waitFor(question{ofTimers, Schedule(ticks, 0)}, 0)
}

// AskForm shows a player a form and waits for the answer. It is FormResponseClosed if they closed it, or left.
func AskForm(player Being, form Form) (FormResponse, error) {
	canWait("AskForm")
	number, err := ShowForm(player, form)
	if err != nil {
		return FormResponseClosed, err
	}
	return waitFor(question{ofForms, number}, player.EntityID()).(FormResponse), nil
}

// Choose shows a player buttons and waits. It is the number of the one they pressed, from 0, or -1.
func Choose(player Being, title, text string, buttons ...string) int {
	form := ButtonForm{Title: title, Body: text, Buttons: buttons}
	answer, _ := AskForm(player, form)
	if pressed, ok := answer.(FormResponseButton); ok {
		return int(pressed)
	}
	return -1
}

// Fetch sends a request to a web service (one that the server's owner allows) and waits for what it answers.
func Fetch(request HTTPRequest) (HTTPResponse, error) {
	canWait("Fetch")
	number, err := HTTPSend(request)
	if err != nil {
		return HTTPResponse{}, err
	}
	got := waitFor(question{ofWeb, number}, 0).(Result[HTTPResponse])
	return got.Value, got.Err
}

// RunJob has another copy of the plugin do long work on another core, and waits for what comes out of
// it. See [OnJob].
func RunJob(name string, input []byte) ([]byte, error) {
	canWait("RunJob")
	number, err := StartJob(name, input)
	if err != nil {
		return nil, err
	}
	got := waitFor(question{ofJobs, number}, 0).(Result[[]byte])
	return got.Value, got.Err
}

// FindNearest looks for the nearest biome or structure, as /locate does, and waits. It is nil if there is none.
func FindNearest(near BlockPos, kind PlaceKind, what string) (*FoundPlace, error) {
	canWait("FindNearest")
	number, err := FindPlace(near, kind, what)
	if err != nil {
		return nil, err
	}
	return waitFor(question{ofPlaces, number}, 0).(*FoundPlace), nil
}

// ----- timers -----

// Timer is something to do later, or again and again.
type Timer struct {
	number uint32
	again  bool
	do     func()
}

var timers = map[uint32]*Timer{}

func timer(ticks, every uint32, do func()) *Timer {
	t := &Timer{Schedule(ticks, every), every > 0, do}
	timers[t.number] = t
	return t
}

// After does something once, after so many ticks (20 a second).
func After(ticks uint32, do func()) *Timer { return timer(ticks, 0, do) }

// Every does something again and again, every so many ticks.
func Every(ticks uint32, do func()) *Timer { return timer(ticks, max(ticks, 1), do) }

// Stop ends it.
func (t *Timer) Stop() {
	if timers[t.number] == t {
		delete(timers, t.number)
		CancelTask(t.number)
	}
}

// ----- what the SDK hears of itself -----

func innerOnTimer(number uint32) Outcome {
	if t := timers[number]; t != nil {
		if !t.again {
			delete(timers, number)
		}
		guarded("a timer", t.do)
		return OutcomeAllow
	}
	return outcomeOf(heard(ofTimers, number, nil))
}

func innerOnFormResponse(_ Player, form uint32, response FormResponse) Outcome {
	return outcomeOf(heard(ofForms, form, response))
}

func innerOnHTTPResponse(request uint32, answer HTTPResponse, err error) Outcome {
	return outcomeOf(heard(ofWeb, request, Result[HTTPResponse]{answer, err}))
}

func innerOnPlaceFound(request uint32, found *FoundPlace) Outcome {
	return outcomeOf(heard(ofPlaces, request, found))
}

func innerOnJobDone(job uint32, _ string, made []byte, err error) Outcome {
	return outcomeOf(heard(ofJobs, job, Result[[]byte]{made, err}))
}

func innerOnQuit(player Player) Outcome {
	answer := hear("OnQuit", doOnQuit, OutcomeUnhandled, OutcomeAllow, func(do func(Player) Outcome) Outcome { return do(player) })
	// (Who left answers no more.)
	var left []uint32
	for of, who := range waiting {
		if of.kind == ofForms && who.player == player.ID {
			left = append(left, of.number)
		}
	}
	slices.Sort(left)
	for _, form := range left {
		heard(ofForms, form, FormResponse(FormResponseClosed))
	}
	if answer == OutcomeUnhandled {
		return OutcomeAllow
	}
	return answer
}
