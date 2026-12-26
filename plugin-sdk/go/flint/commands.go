package flint

import (
	"fmt"
	"strings"
)

// Command is a command of the plugin's (AddCommand). What does not fit one of its forms never gets to it.
type Command struct {
	// Its name without the slash.
	Name string
	// One line about what it does.
	Description string
	// How to use it, shown when it is used wrongly. (One with forms needs none.)
	Usage string
	// Other names for it.
	Aliases []string
	// The operator level needed; 0 for everyone.
	OpLevel uint8
	// A permission that is needed instead of the level: the plugin's id, a dot, then a name.
	Permission string
	// The ways to write it, each part by part (PartWord, PartPlayer and so on); one without any part is
	// the name alone. Both editions show and complete them. Without forms a command takes any words.
	Forms [][]CommandPart
	// What it does. It runs in a task, so it can wait. An error is told to whoever ran it, in red.
	Run func(call *Call) error
	// The words that could stand where the last of `call.Args` is, for commands without forms (Java only).
	Complete func(call *Call) []string
}

// By their names. An alias has its place in the other map, as a command's own name comes first.
var commands, aliases = map[string]*Command{}, map[string]*Command{}

func commandOf(name string) *Command {
	if c := commands[name]; c != nil {
		return c
	}
	return aliases[name]
}

// AddCommand adds a command to the game. This can be done from Enable on.
func AddCommand(c Command) {
	if c.Run == nil {
		panic("the command /" + c.Name + " has no Run")
	}
	RegisterCommand(NewCommandSpec(c.Name, func(spec *CommandSpec) {
		spec.Description, spec.Usage, spec.Aliases, spec.OpLevel, spec.Forms = c.Description, c.Usage, c.Aliases, c.OpLevel, c.Forms
		if c.Permission != "" {
			spec.Permission = &c.Permission
		}
	}))
	commands[strings.ToLower(c.Name)] = &c
	for _, alias := range c.Aliases {
		aliases[strings.ToLower(alias)] = &c
	}
}

func innerOnCommand(sender CommandSender, name string, args []string) Outcome {
	c := commandOf(name)
	if c == nil {
		return OutcomeUnhandled
	}
	call := &Call{Sender: sender, Command: name, Args: args, now: true}
	if len(c.Forms) > 0 {
		call.given = map[string]CommandValue{}
		for _, part := range CommandValues() {
			call.given[part.Name] = part.Value
		}
	}
	Go(func() {
		defer func() {
			if e := recover(); e != nil {
				failed("/"+name, e)
				call.Refuse("An error occurred trying to execute that command")
			}
		}()
		if err := c.Run(call); err != nil {
			call.Refuse(err.Error())
		}
	})
	call.now = false
	return OutcomeAllow
}

func innerOnComplete(sender CommandSender, name string, args []string) []string {
	c := commandOf(name)
	if c == nil || c.Complete == nil {
		return hearOpen("OnComplete", doOnComplete, func(do func(CommandSender, string, []string) []string) []string { return do(sender, name, args) })
	}
	typed := ""
	if len(args) > 0 {
		typed = strings.ToLower(args[len(args)-1])
	}
	out := []string{}
	guarded("/"+name, func() {
		for _, word := range c.Complete(&Call{Sender: sender, Command: name, Args: args}) {
			if strings.HasPrefix(strings.ToLower(word), typed) {
				out = append(out, word)
			}
		}
	})
	return out
}

// Call is a command that somebody runs.
type Call struct {
	// Who runs it: a player, the console, a command block, a function.
	Sender CommandSender
	// The command's name.
	Command string
	// The words after it.
	Args  []string
	given map[string]CommandValue
	now   bool
}

// Me is the player who runs it, or an error if it is somebody else, such as the console.
func (c *Call) Me() (Player, error) {
	if p, ok := c.Sender.(Player); ok {
		return p, nil
	}
	return Player{}, Refused("Only a player can do this")
}

// SenderName is the name of the player who runs it, or `Server`.
func (c *Call) SenderName() string {
	if player, err := c.Me(); err == nil {
		return player.Name
	}
	return "Server"
}

// Arg is one of the words after the command's name, from 0, or something else if there are fewer.
func (c *Call) Arg(i int, otherwise string) string {
	if i < len(c.Args) {
		return c.Args[i]
	}
	return otherwise
}

// Reply answers whoever ran it, also after a wait.
func (c *Call) Reply(message string) {
	if c.now {
		ReplyTo(message)
	} else if player, err := c.Me(); err == nil {
		player.SendMessage(message)
	} else {
		Info(message)
	}
}

// Replyf is Reply with values put into the message, as fmt.Sprintf does it.
func (c *Call) Replyf(format string, values ...any) { c.Reply(fmt.Sprintf(format, values...)) }

// Refuse tells them in red why it cannot be done. It has failed, for command blocks too.
func (c *Call) Refuse(why string) {
	if c.now {
		Refuse(why)
	} else {
		c.Reply("§c" + why)
	}
}

// ----- what the parts of its form were given -----

// Has says whether a part was typed.
func (c *Call) Has(part string) bool {
	_, ok := c.given[part]
	return ok
}

func given[T any](c *Call, part string) T {
	value, ok := c.given[part]
	if !ok {
		panic(fmt.Sprintf("/%s was typed without %s", c.Command, part))
	}
	own, ok := value.(T)
	if !ok {
		panic(fmt.Sprintf("/%s has something else for %s: %v", c.Command, part, value))
	}
	return own
}

// Text is what was typed for a PartText, PartChoice, PartName, PartRest or PartBlock.
func (c *Call) Text(part string) string {
	if block, ok := c.given[part].(CommandValueBlock); ok {
		return string(block)
	}
	return string(given[CommandValueText](c, part))
}

// Whole is what was typed for a PartWhole, or the ticks of a PartTime.
func (c *Call) Whole(part string) int { return int(given[CommandValueWhole](c, part)) }

// Number is what was typed for a PartNumber.
func (c *Call) Number(part string) float64 { return float64(given[CommandValueNumber](c, part)) }

// YesNo is what was typed for a PartYesNo.
func (c *Call) YesNo(part string) bool { return bool(given[CommandValueYesNo](c, part)) }

// Player is who a PartPlayer names.
func (c *Call) Player(part string) Player { return given[Player](c, part) }

// Players is who a PartPlayers names.
func (c *Call) Players(part string) []Player { return given[CommandValuePlayers](c, part) }

// Entity is what a PartEntity finds.
func (c *Call) Entity(part string) Entity { return given[Entity](c, part) }

// Entities is what a PartEntities finds.
func (c *Call) Entities(part string) []Entity { return given[CommandValueEntities](c, part) }

// Position is the place of a PartPosition.
func (c *Call) Position(part string) Location { return given[Location](c, part) }

// BlockPosition is the place of a PartBlockPosition.
func (c *Call) BlockPosition(part string) BlockPos { return given[BlockPos](c, part) }

// Item is what was typed for a PartItem.
func (c *Call) Item(part string) ItemStack { return given[ItemStack](c, part) }

// Dimension is what was typed for a PartDimension.
func (c *Call) Dimension(part string) Dimension {
	return given[CommandValueDimension](c, part).Value
}

// ----- the parts -----

// PartWord is this word itself.
func PartWord(word string) CommandPart { return CommandPart{word, CommandTakesWord} }

// PartChoice is one of these words.
func PartChoice(name string, words ...string) CommandPart {
	return CommandPart{name, CommandTakesChoice(words)}
}

// PartYesNo is `true` or `false`.
func PartYesNo(name string) CommandPart { return CommandPart{name, CommandTakesYesNo} }

// PartWhole is a number without a point, from least to most.
func PartWhole(name string, least, most int) CommandPart {
	return CommandPart{name, CommandTakesWhole{Pair[int32, int32]{int32(least), int32(most)}}}
}

// PartNumber is a number from least to most.
func PartNumber(name string, least, most float64) CommandPart {
	return CommandPart{name, CommandTakesNumber{Pair[float64, float64]{least, most}}}
}

// PartTime is a length of time: `90s`, `2d` or a number of ticks. Call.Whole has the ticks.
func PartTime(name string) CommandPart { return CommandPart{name, CommandTakesTime} }

// PartPlayer is one player who is here. (Selectors such as @p are for operators, as in the game's own commands.)
func PartPlayer(name string) CommandPart { return CommandPart{name, CommandTakesPlayer} }

// PartPlayers is players who are here: one by name, or those a selector finds.
func PartPlayers(name string) CommandPart { return CommandPart{name, CommandTakesPlayers} }

// PartEntity is one entity: `@n[type=cow]`.
func PartEntity(name string) CommandPart { return CommandPart{name, CommandTakesEntity} }

// PartEntities is any number of entities.
func PartEntities(name string) CommandPart { return CommandPart{name, CommandTakesEntities} }

// PartPosition is a place: `10 64 -3`, `~ ~1 ~` or `^ ^ ^5`.
func PartPosition(name string) CommandPart { return CommandPart{name, CommandTakesPosition} }

// PartBlockPosition is the place of a block.
func PartBlockPosition(name string) CommandPart { return CommandPart{name, CommandTakesBlockPosition} }

// PartItem is an item: `diamond_sword`, or one of a plugin's.
func PartItem(name string) CommandPart { return CommandPart{name, CommandTakesItem} }

// PartBlock is a block, with its properties if they are typed: `oak_stairs[facing=east]`.
func PartBlock(name string) CommandPart { return CommandPart{name, CommandTakesBlock} }

// PartDimension is a dimension: `the_nether`.
func PartDimension(name string) CommandPart { return CommandPart{name, CommandTakesDimension} }

// PartName is a word out of a list that SetCommandNames says and can change.
func PartName(name, list string) CommandPart { return CommandPart{name, CommandTakesName(list)} }

// PartText is one word, or several in quotes.
func PartText(name string) CommandPart { return CommandPart{name, CommandTakesText} }

// PartRest is all the rest of the line. Only the last part can be this.
func PartRest(name string) CommandPart { return CommandPart{name, CommandTakesRest} }
