package main

// `/reload all` has the players quit the world and come back by themselves: how Mojang's server
// says so. (Flint says the same after a live update that changed what a game is told on joining.)
func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "reloadall", What: "a measurement: what a player is told by `/transfer` and by `/reload all` (for -bds alone: the script ends with the server's players gone)",
		Measure: true, Spot: [2]int{4200, 900},
		Run: func(e *Env) {
			c := e.Join("Stayer")
			c.Ticks(20)
			e.Phase("reload")
			e.Console("reload")
			c.Ticks(40)
			e.Phase("transfer")
			e.Console("transfer %s 192.0.2.1 19132", c.Name)
			c.Ticks(40)
			e.Phase("reload all")
			e.Console("op %s", c.Name)
			c.Ticks(20)
			c.Command("/reload all")
			c.Ticks(100)
		},
	})
}
