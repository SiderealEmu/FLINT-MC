using System.Text.Json;
using System.Text.Json.Serialization;

/// <summary>
/// Players sell to each other: <c>/auction sell 5</c> puts what one holds on offer, and <c>/auction</c> shows all there is in a
/// menu. Buyer and seller need not be there together: what is due to somebody waits for them.
/// </summary>
public sealed class AuctionPlugin : Plugin
{
    /// <summary>How many offers a page of the menu has. Below them is a row with what turns the pages.</summary>
    private const int PageSize = 45;
    private const int Back = 45, Middle = 49, On = 53;

    private static readonly Setting<string> currency = Settings.Text("currency", "minecraft:emerald", "The item that players pay with.");
    private static readonly Setting<int> most = Settings.Whole("offers.most", 5, 1, 100, "How many offers a player may have at a time.");
    private static readonly Setting<int> lasts = Settings.Time("offers.last", "2d", "How long an offer stands before the seller gets the item back.");

    private sealed record Offer(int Id, string Seller, string SellerName, ItemStack Item, int Price);

    /// <summary>Who looks at which menu, and which offers are in its slots.</summary>
    private readonly Dictionary<int, (int Menu, string? Only, int Page, List<Offer> Offers)> looking = [];

    public override void Enable()
    {
        Db.Batch("""
            CREATE TABLE IF NOT EXISTS offers (id INTEGER PRIMARY KEY, seller TEXT, name TEXT, item TEXT, price INTEGER, ends INTEGER);
            CREATE TABLE IF NOT EXISTS due (uuid TEXT, item TEXT);
            """);
        new Command("auction")
            .Description("Buy from other players, or sell to them")
            .Aliases("ah")
            .Form()
            .Form(Part.Word("sell"), Part.Whole("price", 1, 10_000))
            .Form(Part.Word("mine"))
            .Run(call =>
            {
                if (call.Player is not { } player) call.Refuse("Only a player can do that");
                else if (call.Has("sell")) Sell(call, player);
                else Show(player, 0, call.Has("mine") ? player.Uuid : null);
            });
        Words.Add("auction.offers", "How many things are on offer", (_, about) => $"{Offers().Count}");

        Events.Join += HandOver;
        Events.Quit += player => looking.Remove(player.Id);
        Events.MenuClose += (player, menu, _) =>
        {
            if (looking.TryGetValue(player.Id, out var looks) && looks.Menu == menu) looking.Remove(player.Id);
        };
        Events.MenuClick += Clicked;
        Timers.Every(20 * 60, EndOld);
    }

    // ----- offers -----

    private static List<Offer> Offers(string? only = null) =>
        [.. Db.Query($"SELECT * FROM offers WHERE {only} IS NULL OR seller = {only} ORDER BY id")
            .Select(row => new Offer(row.Whole("id"), row.Text("seller"), row.Text("name"), Read(row.Text("item")), row.Whole("price")))];

    /// <summary>Takes an offer off the list. False: somebody was faster.</summary>
    private static bool TakeOff(Offer offer) => Db.Execute($"DELETE FROM offers WHERE id = {offer.Id}") > 0;

    private static void Sell(CommandCall call, Player player)
    {
        int slot = Server.HeldSlot(player) ?? 0;
        if (Server.Inventory(player)[slot] is not { } item)
        {
            call.Refuse("Hold what you want to sell");
            return;
        }
        if (Offers(player.Uuid).Count >= most)
        {
            call.Refuse($"You have {most} things on offer already");
            return;
        }
        int price = call.Whole("price");
        Server.SetSlot(player, slot);
        long ends = Now + lasts / 20;
        Db.Execute($"INSERT INTO offers (seller, name, item, price, ends) VALUES ({player.Uuid}, {player.Name}, {Written(item)}, {price}, {ends})");
        call.Reply($"§a{Called(item)} is on offer for {price}");
    }

    private static void EndOld()
    {
        foreach (var row in Db.Query($"DELETE FROM offers WHERE ends <= {Now} RETURNING seller, item"))
        {
            Give(row.Text("seller"), Read(row.Text("item")), "§7Nobody wanted your {0}: here it is again");
        }
    }

    private static long Now => DateTimeOffset.UtcNow.ToUnixTimeSeconds();

    // ----- the menu -----

    private void Show(Player player, int page, string? only)
    {
        var offers = Offers(only);
        int pages = Math.Max((offers.Count + PageSize - 1) / PageSize, 1);
        page = Math.Clamp(page, 0, pages - 1);
        List<Offer> here = [.. offers.Skip(page * PageSize).Take(PageSize)];
        List<MenuItem> items = [.. here.Select((offer, slot) => new MenuItem(slot, offer.Item with
        {
            Lore = [.. offer.Item.Lore, $"§e{offer.Price} {CurrencyName}", offer.Seller == player.Uuid ? "§7Yours: click to take it back" : $"§7from {offer.SellerName}"],
        }))];
        if (page > 0) items.Add(new(Back, new ItemStack("arrow") { Name = "Back" }));
        if (page < pages - 1) items.Add(new(On, new ItemStack("arrow") { Name = "On" }));
        items.Add(new(Middle, new ItemStack("paper") { Name = offers.Count == 0 ? "Nothing is on offer" : $"Page {page + 1} of {pages}" }));
        int menu = Server.ShowMenu(player, new ItemMenu(only == null ? "Auction" : "Your offers", 6) { Items = items });
        looking[player.Id] = (menu, only, page, here);
    }

    private void Clicked(Player player, int menu, int slot, MenuClick click)
    {
        if (!looking.TryGetValue(player.Id, out var looks) || looks.Menu != menu) return;
        if (slot is Back or On)
        {
            Show(player, looks.Page + (slot == On ? 1 : -1), looks.Only);
        }
        else if (slot < looks.Offers.Count)
        {
            Server.CloseMenu(player);
            Choose(player, looks.Offers[slot]);
        }
    }

    private static async void Choose(Player player, Offer offer)
    {
        if (offer.Seller == player.Uuid)
        {
            if (TakeOff(offer)) Give(player.Uuid, offer.Item, "§aHere is your {0}");
            return;
        }
        if (!await Forms.Confirm(player, "Auction", $"Buy {Called(offer.Item)} for {offer.Price} {CurrencyName}?", "Buy")) return;

        // While they thought about it others went on: all is looked at anew.
        int paid = Server.TakeItem(player, currency, offer.Price);
        if (paid == offer.Price && TakeOff(offer))
        {
            Give(player.Uuid, offer.Item, "§aYou bought {0}");
            Give(offer.Seller, new ItemStack(currency, offer.Price), $"§a{player.Name} bought your {Called(offer.Item)}: here is {{0}}");
            return;
        }
        if (paid > 0) Give(player.Uuid, new ItemStack(currency, paid), "");
        player.SendMessage(paid < offer.Price ? $"§cThat takes {offer.Price} {CurrencyName}" : "§cSomebody was faster");
    }

    // ----- what is due to somebody -----

    /// <summary>Gives somebody something, now or when they come back.</summary>
    private static void Give(string uuid, ItemStack item, string says)
    {
        if (Server.OnlinePlayers().FirstOrDefault(p => p.Uuid == uuid) is { } player)
        {
            player.GiveItem(item);
            if (says != "") player.SendMessage(string.Format(says, Called(item)));
        }
        else
        {
            Db.Execute($"INSERT INTO due VALUES ({uuid}, {Written(item)})");
        }
    }

    private static void HandOver(Player player)
    {
        var due = Db.Query($"DELETE FROM due WHERE uuid = {player.Uuid} RETURNING item");
        if (due.Count == 0) return;
        foreach (var row in due) player.GiveItem(Read(row.Text("item")));
        player.SendMessage($"§aFrom the auction: {string.Join(", ", due.Select(row => Called(Read(row.Text("item")))))}");
    }

    // ----- items in words -----

    private static string Called(ItemStack item) => $"{(item.Count > 1 ? $"{item.Count} " : "")}{item.Name ?? Plain(item.Id)}";

    private static string Plain(string id) => id.Split(':')[^1].Replace('_', ' ');

    private static string CurrencyName => Plain(currency);

    private static string Written(ItemStack item) => JsonSerializer.Serialize(item, Json.Default.ItemStack);

    private static ItemStack Read(string item) => JsonSerializer.Deserialize(item, Json.Default.ItemStack)!;
}

/// <summary>(The compiler writes what turns these into JSON and back.)</summary>
[JsonSerializable(typeof(ItemStack))]
internal sealed partial class Json : JsonSerializerContext;
