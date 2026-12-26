// A plugin that greets who joins, and has a command. Both work the same for Java and Bedrock players.
package main

import "github.com/SiderealEmu/FLINT-MC/plugin-sdk/go/flint"

func init() {
	flint.Register(flint.Plugin{
		Info: flint.NewPluginInfo("hello-go", "Hello Go", "0.1.0", func(info *flint.PluginInfo) {
			info.Description = "Greets who joins"
		}),
		Enable: enable,
	})
	flint.OnJoin(welcome)
}

func main() {}

func enable() error {
	flint.AddCommand(flint.Command{
		Name:        "hello",
		Description: "Say hello",
		Usage:       "/hello [name]",
		Run: func(call *flint.Call) error {
			call.Replyf("§eHello, %s!", call.Arg(0, call.SenderName()))
			return nil
		},
	})
	flint.Info("ready")
	return nil
}

func welcome(player flint.Player) flint.Outcome {
	// (They were here all along when the server has only been updated.)
	if player.CarriedOver() {
		return flint.Allow
	}
	edition := "Bedrock"
	if player.Edition == flint.EditionJava {
		edition = "Java"
	}
	player.SendMessage("§aWelcome, " + player.Name + "! §7You joined from " + edition + " Edition.")
	return flint.Allow
}
