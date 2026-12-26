# /function frostfall:wand: a wand for whoever asks, and a word about it in their own language.
give @s stick[item_model="frostfall:frost_wand",item_name={translate:"item.frostfall.frost_wand",fallback:"Frost Wand"}]
tellraw @s {translate:"frostfall.wand.given",color:"aqua"}
playsound frostfall:chime master @s
