package flint

import "iter"

// SlotClick is a click on a slot of an item menu.
type SlotClick struct {
	// Slot is counted from 0 at the top left.
	Slot  uint32
	Click MenuClick
}

// ShownMenu is an item menu on a player's screen, whose clicks a task waits for: see [OpenMenu].
type ShownMenu struct {
	// Number is what OnMenuTake and OnMenuChange know it by.
	Number uint32
	player ID
	clicks []SlotClick
	left   []MenuItem
	gone   bool
}

// Those on players' screens, by their numbers.
var onScreen = map[uint32]*ShownMenu{}

// OpenMenu shows a player an item menu. A task can wait for the clicks:
//
//	shop, err := flint.OpenMenu(player, menu)
//	if err != nil {
//		return err
//	}
//	for click := range shop.Clicks() {
//		if click.Slot == 26 {
//			shop.Close()
//		}
//	}
func OpenMenu(player Being, menu ItemMenu) (*ShownMenu, error) {
	number, err := ShowMenu(player, menu)
	if err != nil {
		return nil, err
	}
	m := &ShownMenu{Number: number, player: player.EntityID()}
	onScreen[number] = m
	return m, nil
}

// Click waits for the next click. It is false when the menu is gone from the screen: they closed it or left, another
// took its place, or it was [ShownMenu.Close]. Clicks that nobody waits for yet are kept.
func (m *ShownMenu) Click() (SlotClick, bool) {
	for len(m.clicks) == 0 {
		if m.gone {
			return SlotClick{}, false
		}
		canWait("ShownMenu.Click")
		waitFor(question{ofMenus, m.Number}, 0)
	}
	click := m.clicks[0]
	m.clicks = m.clicks[1:]
	return click, true
}

// Clicks are all of them, one after another, until the menu is gone from the screen.
func (m *ShownMenu) Clicks() iter.Seq[SlotClick] {
	return func(yield func(SlotClick) bool) {
		for {
			if click, ok := m.Click(); !ok || !yield(click) {
				return
			}
		}
	}
}

// Items are what is in its open slots, or was as it went from the screen.
func (m *ShownMenu) Items() []MenuItem {
	if m.gone {
		return m.left
	}
	return MenuItems(m.player)
}

// Close takes it from the screen.
func (m *ShownMenu) Close() {
	if !m.gone {
		CloseMenu(m.player)
	}
}

func innerOnMenuClick(player Player, menu uint32, slot uint32, click MenuClick) Outcome {
	m := onScreen[menu]
	if m == nil {
		return hear("OnMenuClick", doOnMenuClick, OutcomeUnhandled, OutcomeAllow, func(do func(Player, uint32, uint32, MenuClick) Outcome) Outcome { return do(player, menu, slot, click) })
	}
	m.clicks = append(m.clicks, SlotClick{slot, click})
	heard(ofMenus, menu, nil)
	return OutcomeAllow
}

func innerOnMenuClose(player Player, menu uint32, items []MenuItem) Outcome {
	m := onScreen[menu]
	if m == nil {
		return hear("OnMenuClose", doOnMenuClose, OutcomeUnhandled, OutcomeAllow, func(do func(Player, uint32, []MenuItem) Outcome) Outcome { return do(player, menu, items) })
	}
	delete(onScreen, menu)
	m.gone, m.left = true, items
	heard(ofMenus, menu, nil)
	return OutcomeAllow
}
