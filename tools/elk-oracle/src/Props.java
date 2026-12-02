import java.lang.reflect.*; import java.util.*;
import org.eclipse.elk.graph.properties.*;
/** Lists every IProperty constant of the given classes: class, field, id, Java type, default. */
public class Props {
  public static void main(String[] a) throws Exception {
    for (String cn : a) {
      Class<?> c = Class.forName(cn);
      for (Field f : c.getFields()) {
        if (!Modifier.isStatic(f.getModifiers()) || !IProperty.class.isAssignableFrom(f.getType())) continue;
        IProperty<?> p = (IProperty<?>) f.get(null);
        Object d;
        try { d = p.getDefault(); } catch (Exception x) { Field df = Property.class.getDeclaredField("defaultValue"); df.setAccessible(true); d = df.get(p); }
        String ds = d == null ? "null" : d instanceof Enum ? ((Enum<?>) d).name()
          : d instanceof Collection ? d.getClass().getSimpleName() + d.toString() : d.toString();
        String t = f.getGenericType().getTypeName().replace("org.eclipse.elk.", "").replaceAll("[a-z.]+\\.([A-Z])", "$1");
        System.out.println(c.getSimpleName() + "\t" + f.getName() + "\t" + p.getId() + "\t" + t + "\t" + ds.replace("\n", " ") + "\t" + (d == null ? "" : d.getClass().getSimpleName()));
      }
    }
  }
}
