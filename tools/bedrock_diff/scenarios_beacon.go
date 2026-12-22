package main

import (
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "beacon", What: "a beacon on one layer of iron: lit, paid for an effect, and its pyramid broken", Packets: []string{"LevelSoundEvent", "PlaySound", "MobEffect", "ItemStackResponse", "ContainerSetData", "BlockActorData"},
		Spot: [2]int{2700, 700},
		Run: func(e *Env) {
			c := e.Join("Watcher")
			x, z := 2700, 700
			e.Place(c, 2700.5, 700.5)
			c.Ticks(10)
			for i := -1; i <= 1; i++ {
				for j := -1; j <= 1; j++ {
					e.Console("setblock %d -60 %d iron_block", x+4+i, z+j)
				}
			}
			e.Phase("light")
			e.Console("setblock %d -59 %d beacon", x+4, z)
			c.Ticks(170)
			e.Phase("pay")
			from := e.giveItem(c, "iron_ingot 1")
			e.Place(c, 2702.5, 700.5)
			c.Look(-90, 40)
			c.selectSlot(7)
			c.Ticks(5)
			on := protocol.BlockPos{int32(x + 4), -59, int32(z)}
			win, ok := c.screen(on)
			e.Check("the beacon opens", ok, "%v", ok)
			if ok {
				id := int32(1)
				sid := slotIn(c, protocol.WindowIDInventory, from).StackNetworkID
				st := moveItem(c, &id, 1, protocol.ContainerHotBar, from, sid, protocol.ContainerBeaconPayment, 27, 0)
				e.Check("the ingot goes in", st == 0, "status %d", st)
				nid := answered(c, protocol.ContainerBeaconPayment, 27)
				d := &protocol.DestroyStackRequestAction{}
				d.Count = 1
				d.Source = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerBeaconPayment}, Slot: 27, StackNetworkID: nid}
				st = stackReq(c, protocol.ItemStackRequest{RequestID: -101, Actions: []protocol.StackRequestAction{&protocol.BeaconPaymentStackRequestAction{PrimaryEffect: 1}, d}})
				e.Check("it takes the ingot", st == 0, "status %d", st)
				c.Ticks(10)
				c.Send(&packet.ContainerClose{WindowID: win.WindowID, ContainerType: win.ContainerType})
			}
			c.Ticks(300)
			e.Phase("break the pyramid")
			e.Console("setblock %d -60 %d air", x+3, z)
			c.Ticks(120)
			e.Phase("tidy")
			clearItems(e, c)
			e.Console("effect clear %s", c.Name)
			for i := -1; i <= 1; i++ {
				for j := -1; j <= 1; j++ {
					e.Console("setblock %d -60 %d air", x+4+i, z+j)
				}
			}
			e.Console("setblock %d -59 %d air", x+4, z)
			c.Ticks(10)
		},
	})
}
