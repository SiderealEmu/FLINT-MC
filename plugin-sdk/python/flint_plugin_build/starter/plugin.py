from flint_plugin import command, on, server


@command
def hello(call):
    """Says hello"""
    call.reply(f"§aHello, {call.player.name if call.player else 'console'}!")


@on.enable
def start():
    print("Hello from Python")


@on.join
def welcome(player):
    server.send_message(player, f"§eWelcome, {player.name}")
