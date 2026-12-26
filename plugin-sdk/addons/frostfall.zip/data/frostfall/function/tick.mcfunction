# Every tick: whoever has ordered snowballs gets them. (Only what a trigger allows can be done by players who are no operators.)
execute as @a[scores={frostfall.order=1..}] run function frostfall:deliver
scoreboard players enable @a frostfall.order
