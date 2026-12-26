# As many as the order says.
execute store result storage frostfall:order count int 1 run scoreboard players get @s frostfall.order
scoreboard players reset @s frostfall.order
function frostfall:hand_over with storage frostfall:order
