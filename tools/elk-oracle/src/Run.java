import java.io.*; import java.nio.file.*; import java.util.*;
import org.eclipse.elk.graph.ElkNode;
import org.eclipse.elk.graph.json.*;
import org.eclipse.elk.core.RecursiveGraphLayoutEngine;
import org.eclipse.elk.core.util.BasicProgressMonitor;
import org.eclipse.elk.core.data.LayoutMetaDataService;
import org.eclipse.elk.alg.layered.options.LayeredMetaDataProvider;
import org.eclipse.elk.core.options.CoreOptions;
import com.google.gson.*;

/** Reads JSON graphs (one per line), lays each out with ELK Java, writes the result graph per line. */
public class Run {
  public static void main(String[] a) throws Exception {
    LayoutMetaDataService.getInstance().registerLayoutMetaDataProviders(new LayeredMetaDataProvider(),
      new org.eclipse.elk.alg.rectpacking.options.RectPackingMetaDataProvider());
    BufferedReader r = new BufferedReader(new InputStreamReader(System.in));
    PrintStream out = new PrintStream(new BufferedOutputStream(System.out), false, "UTF-8");
    String line;
    while ((line = r.readLine()) != null) {
      try {
        JsonObject jo = JsonParser.parseString(line).getAsJsonObject();
        JsonImporter imp = new JsonImporter();
        ElkNode g = imp.transform(jo);
        new RecursiveGraphLayoutEngine().layout(g, new BasicProgressMonitor());
        imp.transferLayout(g);
        out.println(jo.toString());
      } catch (Throwable t) { out.println("{\"error\":" + new Gson().toJson(t.toString()) + "}"); }
      out.flush();
    }
  }
}
