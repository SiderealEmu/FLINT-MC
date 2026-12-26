# /trigger frostfall.help: words to click on in the chat. For Bedrock's players they are buttons.
scoreboard players reset @s frostfall.help
tellraw @s {"translate":"frostfall.help.about","fallback":"-- Frostfall --","color":"aqua"}
tellraw @s ["* ",{"translate":"frostfall.help.journal","fallback":"[Open the journal]","color":"green","click_event":{"action":"show_dialog","dialog":"frostfall:journal"}}]
tellraw @s ["* ",{"translate":"frostfall.journal.order","fallback":"Order snowballs"}," ",{"text":"[4]","color":"green","click_event":{"action":"run_command","command":"/trigger frostfall.order set 4"}}," ",{"text":"[16]","color":"green","click_event":{"action":"run_command","command":"/trigger frostfall.order set 16"}}]
