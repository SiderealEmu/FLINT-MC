#!/bin/bash
# play.sh NAME DISPLAY: what a player does with mouse and keys, each checked at the server.
N=$1; export DISPLAY=:$2 J=${J:-/tmp/java_clients/server}; L=$J/log.txt; O=${CLIENTS:-/tmp/java_clients}/play-$N; mkdir -p $O; rm -f $O/*
c(){ echo "$1" > $J/in; }
k(){ xdotool "$@"; }
ask(){ # what, command, pattern that must come
  local n=$(wc -l < $L); c "$2"; for i in 1 2 3 4 5 6 7 8; do sleep 0.25; tail -n +$((n+1)) $L | grep -q "$3" && { echo "ok   $1"; return; }; done; echo "BAD  $1: $(tail -n +$((n+1)) $L | tail -2 | cut -c1-200)"; }
pic(){ bash "$(dirname "$0")/picture.sh" $D $O/$1.png; }; D=$2
c "forceload add 0 0 20 20"; c "tp $N 10.5 101 10.5 0 20"; c "gamemode creative $N"; sleep 2; c "kill @e[type=!player]"; c "fill 0 100 0 20 100 20 grass_block"; sleep 0.5; c "gamemode survival $N"; c "clear $N"; c "fill 0 100 0 20 100 20 grass_block"; c "fill 0 101 0 20 110 20 air"; c "tp $N 10.5 101 10.5 0 20"; c "xp set $N 0 levels"; c "time set noon"; c "gamerule minecraft:spawn_mobs false"
c "item replace entity $N hotbar.0 with diamond_sword"; c "item replace entity $N hotbar.1 with stone 20"; c "item replace entity $N hotbar.2 with diamond_shovel"; c "item replace entity $N hotbar.3 with oak_sign 3"; c "item replace entity $N hotbar.4 with cooked_beef 5"; c "item replace entity $N hotbar.5 with bow"; c "item replace entity $N hotbar.6 with arrow 10"; c "item replace entity $N hotbar.7 with shield"
c "summon cow 10.5 101 12.5 {NoAI:1b}"; sleep 2.5
k key 1; sleep 0.7; k click 1; sleep 0.8; k click 1; sleep 0.8; pic cow; ask "a hit" "data get entity @e[type=cow,limit=1] Health" "[1-4]\.0f\|No entity"
c "kill @e[type=cow]"; c "kill @e[type=item]"; c "tp $N 10.5 101 10.5 0 45"; sleep 0.6
k key 2; sleep 0.3; k click 3; sleep 0.5; ask "placing" "execute if block 10 101 12 stone" "passed"
ask "one less in the hand" "data get entity $N SelectedItem" "count: 19"
c "fill 0 101 0 20 110 20 air"; k key 3; sleep 0.3; k mousedown 1; sleep 1.5; k mouseup 1; sleep 0.6; ask "digging" "execute if block 10 100 12 air" "passed"; pic dug
k keydown w; sleep 0.6; k keyup w; sleep 0.3; ask "walking" "execute unless entity @e[name=$N,x=10,y=100,z=10,dx=1,dy=3,dz=0]" "passed"
c "fill 0 100 0 20 100 20 grass_block"; c "fill 0 101 0 20 110 20 air"; c "tp $N 10.5 101 10.5 0 45"; sleep 0.6
k key 4; sleep 0.3; k click 3; sleep 0.8; k type "Hello"; sleep 0.3; pic sign; k key Escape; sleep 0.5; ask "a sign" "data get block 10 101 12 front_text" "Hello"
c "fill 0 101 0 20 110 20 air"; c "setblock 10 101 12 chest{Items:[{Slot:0b,id:\"minecraft:diamond\",count:3}]}"; c "tp $N 10.5 101 10.5 0 35"; sleep 0.6
k key 9; k click 3; sleep 1.0; pic chest; 
# the first slot of the chest: in the middle of the window at scale 2 (176x166 screen)
k mousemove $((85+427-88*2+16)) $((60+240-83*2+18*2+8)); sleep 0.2; k keydown Shift_L; k click 1; k keyup Shift_L; sleep 0.4; k key Escape; sleep 0.4
ask "taking from a chest" "clear $N diamond 0" "Found 3"
c "fill 0 101 0 20 110 20 air"; k key 5; c "effect give $N hunger 3 255"; sleep 3; k mousedown 3; sleep 1; pic eat; sleep 1.3; k mouseup 3; ask "eating" "clear $N cooked_beef 0" "Found 4"
c "fill 0 101 0 20 110 20 air"; k key 6; sleep 0.2; k mousedown 3; sleep 1.2; pic bow; k mouseup 3; sleep 0.5; ask "a bow" "clear $N arrow 0" "Found 9"
k key 3; sleep 0.2; k key q; sleep 0.4; ask "dropping" "execute if entity @e[type=item,nbt={Item:{id:\"minecraft:diamond_shovel\"}}]" "passed"
k key 1; sleep 0.4; k key f; sleep 0.6; ask "swapping hands" "data get entity $N equipment.offhand.id" "diamond_sword"
k keydown Shift_L; sleep 0.4; ask "sneaking" "execute as $N if predicate {type:\"minecraft:entity_properties\",entity:\"this\",predicate:{flags:{is_sneaking:true}}}" "passed"; k keyup Shift_L
k key t; sleep 0.5; k type "hi there"; k key Return; sleep 0.5; grep -q "$N.*hi there" $L && echo "ok   chat" || echo "BAD  chat"
k key slash; sleep 0.5; k type "xp add @s 5 levels"; k key Return; sleep 0.5; ask "a command" "xp query $N levels" " 5 "
c "summon armor_stand 10.5 101 12.5"; c "item replace entity $N hotbar.0 with iron_helmet"; c "tp $N 10.5 101 10.5 0 20"; sleep 0.8; k key 1; sleep 0.2; k click 3; sleep 0.6; ask "dressing an armor stand" "data get entity @e[type=armor_stand,limit=1] equipment.head.id" "iron_helmet"
c "kill @e[type=armor_stand]"; c "summon pig 10.5 101 12.5 {NoAI:1b,equipment:{saddle:{id:\"minecraft:saddle\"}}}"; c "clear $N"; c "tp $N 10.5 101 10.5 0 20"; sleep 0.8; k click 3; sleep 0.8; ask "riding" "data get entity $N RootVehicle.Entity.id" "pig"; pic pig
k keydown Shift_L; sleep 0.5; k keyup Shift_L; sleep 0.3; ask "getting off" "execute unless data entity $N RootVehicle" "passed"
c "tp @e[type=pig] 0 200 0"; c "kill @e[type=pig]"; c "gamemode creative $N"; c "tp $N 10.5 101 10.5 0 45"; sleep 1; k key 1; sleep 0.3; k click 2; sleep 0.5; ask "picking a block" "data get entity $N SelectedItem.id" "grass_block"
k click 1; sleep 0.5; ask "breaking at once" "execute if block 10 100 12 air" "passed"
c "tp $N 10.5 101 10.5 0 -45"; k key e; sleep 1.2; pic creative; k key e; sleep 0.3; pic end
ask "still here" "list" "$N"
