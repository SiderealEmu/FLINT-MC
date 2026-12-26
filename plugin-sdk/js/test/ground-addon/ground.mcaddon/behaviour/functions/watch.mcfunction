# Whoever stands on gold rises: every tick, for each of them
execute as @a at @s if block ~ ~-1 ~ gold_block run effect @s levitation 1 3 true
execute as @a[tag=wants_tricks] run function tricks/all
