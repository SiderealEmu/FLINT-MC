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
    # (They were here all along when the server has only been updated.)
    if server.carried_over(player):
        return
    server.send_message(player, f"§eWelcome, {player.name}")
