package flint.tools;

import java.util.Map;
import java.util.Properties;
import org.teavm.classlib.ResourceSupplier;
import org.teavm.classlib.ResourceSupplierContext;
import org.teavm.model.ClassHierarchy;
import org.teavm.model.ClassHolder;
import org.teavm.model.ClassHolderTransformer;
import org.teavm.model.ClassHolderTransformerContext;
import org.teavm.model.ClassReader;
import org.teavm.model.ElementModifier;
import org.teavm.model.MethodHolder;
import org.teavm.model.ValueType;
import org.teavm.model.emit.ProgramEmitter;
import org.teavm.vm.spi.TeaVMHost;
import org.teavm.vm.spi.TeaVMPlugin;

/** What is different for a plugin as TeaVM compiles it, which otherwise makes things for browsers. */
public class ForFlint implements TeaVMPlugin, ClassHolderTransformer, ResourceSupplier {
    private static final String EVENTS = "flint.Events";
    private Properties project;

    @Override
    public void install(TeaVMHost host) {
        project = host.getProperties();
        host.add(this);
    }

    /** All the files in the project's {@code src/main/resources} go into the plugin. */
    @Override
    public String[] supplyResources(ResourceSupplierContext context) {
        String names = context.getProperties().getProperty("flint.resources", "");
        return names.isEmpty() ? new String[0] : names.split("\n");
    }

    @Override
    public void transformClass(ClassHolder type, ClassHolderTransformerContext context) {
        switch (type.getName()) {
            case "java.lang.Throwable" -> trace(type, context.getHierarchy());
            case "java.lang.System" -> clock(type, context.getHierarchy());
            case "flint.About" -> about(type, context);
            case "flint.Exports" -> events(type, context.getHierarchy());
            default -> {}
        }
    }

    /** The server knows where an exception comes from, no browser is asked. */
    private void trace(ClassHolder type, ClassHierarchy all) {
        for (MethodHolder method : type.getMethods()) {
            if (!method.getName().equals("fillInStackTrace")) continue;
            var code = ProgramEmitter.create(method, all);
            var self = code.var(0, type);
            var elements = ValueType.arrayOf(ValueType.object("java.lang.StackTraceElement"));
            self.setField("stackTrace", code.invoke("flint.Trace", "take", elements));
            self.returnValue();
        }
    }

    private void clock(ClassHolder type, ClassHierarchy all) {
        for (MethodHolder method : type.getMethods()) {
            if (method.getName().equals("nanoTime")) ProgramEmitter.create(method, all).invoke("flint.Trace", "nanoTime", ValueType.LONG).returnValue();
        }
    }

    /** What the project's build file says. */
    private void about(ClassHolder type, ClassHolderTransformerContext context) {
        for (MethodHolder method : type.getMethods()) {
            if (!method.hasModifier(ElementModifier.NATIVE)) continue;
            method.getModifiers().remove(ElementModifier.NATIVE);
            var code = ProgramEmitter.create(method, context.getHierarchy());
            if (!method.getName().equals("made")) {
                code.constant(project.getProperty("flint." + method.getName(), "")).returnValue();
                continue;
            }
            String main = project.getProperty("flint.main");
            wrong(main, context.getHierarchy());
            code.construct(main).returnValue();
        }
    }

    private static void wrong(String main, ClassHierarchy all) {
        ClassReader made = all.getClassSource().get(main);
        String why = made == null ? "is not there"
            : !all.isSuperType("flint.Plugin", main, false) ? "does not extend flint.Plugin"
            : made.hasModifier(ElementModifier.ABSTRACT) ? "is abstract"
            : made.getMethods().stream().noneMatch(m -> m.getName().equals("<init>") && m.parameterCount() == 0) ? "has no constructor that takes nothing"
            : null;
        if (why != null) throw new IllegalStateException("flint { main = \"" + main + "\" }: that class " + why);
    }

    /** Nothing of an event is brought across that the plugin has no method for. */
    private void events(ClassHolder type, ClassHierarchy all) {
        String main = project.getProperty("flint.main");
        var idle = new java.util.HashMap<String, MethodHolder>();
        for (MethodHolder method : type.getMethods()) idle.put(method.getName(), method);
        for (Map.Entry<String, MethodHolder> event : idle.entrySet()) {
            MethodHolder nothing = idle.get(event.getKey() + "Unhandled");
            if (nothing == null || heard(event.getKey(), main, all)) continue;
            MethodHolder method = event.getValue();
            var code = ProgramEmitter.create(method, all);
            if (nothing.getResultType() == ValueType.VOID) {
                code.invoke("flint.Exports", nothing.getName());
                code.exit();
            } else {
                code.invoke("flint.Exports", nothing.getName(), nothing.getResultType()).returnValue();
            }
        }
    }

    private static boolean heard(String event, String main, ClassHierarchy all) {
        for (String name = main; name != null && !name.equals(EVENTS); ) {
            ClassReader type = all.getClassSource().get(name);
            if (type == null) return true;
            if (type.getMethods().stream().anyMatch(m -> m.getName().equals(event))) return true;
            name = type.getParent();
        }
        return false;
    }
}
