# Every tick: whoever has ordered snowballs gets them. (Only what a trigger allows can be done by players who are no operators.)
execute as @a[scores={frostfall.order=1..}] run function frostfall:deliver
execute as @a[scores={frostfall.help=1..}] run function frostfall:help
scoreboard players enable @a frostfall.order
scoreboard players enable @a frostfall.help
