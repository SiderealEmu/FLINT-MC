tag @s remove wants_tricks

setblock 5 -60 5 stone_block_slab ["stone_slab_type"="sandstone"]
/setblock 6 -60 5 ground:lamp ["ground:lit"=true]
give @s ground:wand
clear @s[hasitem={item=dirt}] dirt
tellraw @s {"rawtext":[{"text":"you have "},{"selector":"@s"}]}
summon ground:mole Digger 7 -60 5
event entity @e[type=ground:mole,name=Digger] ground:grow
scriptevent ground:say done
playsound random.levelup @s
