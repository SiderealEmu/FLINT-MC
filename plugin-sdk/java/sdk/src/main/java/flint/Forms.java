package flint;

import java.util.function.Consumer;

/** Forms whose answers go to a function. */
public final class Forms {
    private Forms() {}

    /** Shows a form. {@code then} gets the answer: {@code FormResponse.CLOSED} if it was closed, nothing at all if the player left. */
    public static void ask(HasId player, Form form, Consumer<FormResponse> then) {
        Waiting.on(Waiting.FORMS, Server.showForm(player, form), player.id(), then);
    }

    /** A form with buttons: {@code then} gets the number of the one that was pressed, from 0. Nothing happens if it is closed. */
    public static void ask(HasId player, ButtonForm form, Consumer<Integer> then) {
        ask(player, Form.buttons(form), answer -> {
            if (answer.button() != null) then.accept(answer.button());
        });
    }

    /** A question to say yes or no to. Closing it is a no. */
    public static void ask(HasId player, ConfirmForm form, Consumer<Boolean> then) {
        ask(player, Form.confirm(form), answer -> then.accept(Boolean.TRUE.equals(answer.confirmed())));
    }

    /** A form to fill in: {@code then} gets what is in its fields, one after another. Nothing happens if it is closed. */
    public static void ask(HasId player, InputForm form, Consumer<java.util.List<FormValue>> then) {
        ask(player, Form.input(form), answer -> {
            if (answer.values() != null) then.accept(answer.values());
        });
    }
}
