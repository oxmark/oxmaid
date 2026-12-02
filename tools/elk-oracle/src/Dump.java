import java.io.*; import java.lang.reflect.*; import java.nio.file.*; import java.util.*;
import org.eclipse.elk.graph.*; import org.eclipse.elk.graph.json.*;
import org.eclipse.elk.core.RecursiveGraphLayoutEngine; import org.eclipse.elk.core.util.*;
import org.eclipse.elk.core.data.LayoutMetaDataService; import org.eclipse.elk.core.testing.TestController;
import org.eclipse.elk.core.alg.ILayoutProcessor; import org.eclipse.elk.core.math.*;
import org.eclipse.elk.graph.properties.*;
import org.eclipse.elk.alg.layered.options.LayeredMetaDataProvider;
import org.eclipse.elk.alg.layered.graph.*;
import com.google.gson.*;

/**
 * Step oracle: lays out one ELK JSON graph with ELK Java and writes the canonical LGraph state before every
 * layered processor, plus the final state and the output JSON.
 * usage: java Dump input.json outdir
 * writes outdir/steps.json ([{"step":k,"proc":"Name","graph":"g1","root":bool}]), outdir/sNNN.json (state
 * before step NNN; the last one is the state after the last step), outdir/out.json (ELK JSON result).
 * A layout with several layered runs (SEPARATE_CHILDREN) gets one run directory per run: outdir/rK/.
 */
public class Dump {
  static Path out; static int run = -1; static int step; static List<JsonObject> steps;
  static Object rootOf(Object g) {
    LGraph lg = (LGraph) g;
    while (lg.getParentNode() != null) lg = lg.getParentNode().getGraph();
    return lg;
  }

  public static void main(String[] a) throws Exception {
    LayoutMetaDataService.getInstance().registerLayoutMetaDataProviders(new LayeredMetaDataProvider(),
      new org.eclipse.elk.alg.rectpacking.options.RectPackingMetaDataProvider());
    String in = new String(Files.readAllBytes(Paths.get(a[0])), "UTF-8");
    out = Paths.get(a[1]); Files.createDirectories(out);
    JsonObject jo = JsonParser.parseString(in).getAsJsonObject();
    JsonImporter imp = new JsonImporter();
    ElkNode g = imp.transform(jo);
    TestController tc = new TestController("org.eclipse.elk.layered");
    final Object[] last = new Object[1];
    tc.addLayoutExecutionListener(new TestController.ILayoutExecutionListener() {
      void ready(Object graph, ILayoutProcessor<?> p, boolean root) {
        Object r = rootOf(graph);
        if (last[0] != r) { flushRun(); run++; step = 0; steps = new ArrayList<>(); last[0] = r; }
        State st = new State((LGraph) r);
        JsonObject s = new JsonObject(); s.addProperty("step", step); s.addProperty("proc", procName(p));
        s.addProperty("graph", st.id(graph)); s.addProperty("root", root); steps.add(s);
        write("s" + String.format("%03d", step) + ".json", st.dump()); step++;
        lastRoot = (LGraph) r;
      }
      public void layoutProcessorReady(ILayoutProcessor<?> p, Object graph, boolean root) { ready(graph, p, root); }
      public void layoutProcessorFinished(ILayoutProcessor<?> p, Object graph, boolean root) { }
    });
    try {
      new RecursiveGraphLayoutEngine().layout(g, tc, new BasicProgressMonitor());
    } finally { flushRun(); }
    imp.transferLayout(g);
    Files.write(out.resolve("in.json"), in.getBytes("UTF-8"));
    Files.write(out.resolve("out.json"), jo.toString().getBytes("UTF-8"));
  }
  static LGraph lastRoot;
  static String procName(Object p) {
    String n = p.getClass().getSimpleName();
    if (n.equals("GraphTransformer")) {
      try { Field f = p.getClass().getDeclaredField("mode"); f.setAccessible(true); n += "(" + f.get(p) + ")"; }
      catch (Exception x) { throw new RuntimeException(x); }
    } else if (n.equals("LayerSweepCrossingMinimizer")) {
      // The greedy switch runs the same class with another CrossMinType.
      try {
        Field f = p.getClass().getDeclaredField("crossMinType"); f.setAccessible(true);
        Object t = f.get(p);
        if (!"BARYCENTER".equals(t.toString())) n += "(" + t + ")";
      } catch (Exception x) { throw new RuntimeException(x); }
    }
    return n;
  }
  static void flushRun() {
    if (run < 0 || lastRoot == null) return;
    write("s" + String.format("%03d", step) + ".json", new State(lastRoot).dump());
    JsonArray arr = new JsonArray(); for (JsonObject s : steps) arr.add(s);
    write("steps.json", arr);
    lastRoot = null;
  }
  static void write(String name, JsonElement e) {
    try {
      Path d = out.resolve("r" + run); Files.createDirectories(d);
      Files.write(d.resolve(name), new GsonBuilder().serializeSpecialFloatingPointValues().create().toJson(e).getBytes("UTF-8"));
    } catch (IOException x) { throw new UncheckedIOException(x); }
  }

  /** Canonical naming and serialization of one LGraph hierarchy. */
  static class State {
    final IdentityHashMap<Object, String> ids = new IdentityHashMap<>();
    final Deque<Object> todo = new ArrayDeque<>();
    final List<Object> order = new ArrayList<>();
    int ng, nn, np, ne, nl, ny;
    final LGraph root;
    State(LGraph root) { this.root = root; visitGraph(root); }

    String id(Object o) {
      String s = ids.get(o);
      if (s != null) return s;
      if (o instanceof LGraph) s = "g" + ng++;
      else if (o instanceof LNode) s = "n" + nn++;
      else if (o instanceof LPort) s = "p" + np++;
      else if (o instanceof LEdge) s = "e" + ne++;
      else if (o instanceof LLabel) s = "l" + nl++;
      else if (o instanceof Layer) s = "y" + ny++;
      else throw new IllegalArgumentException(o.getClass().getName());
      ids.put(o, s); order.add(o); todo.add(o);
      return s;
    }
    void visitGraph(LGraph g) {
      id(g);
      for (LNode n : g.getLayerlessNodes()) visitNode(n);
      for (Layer y : g.getLayers()) { id(y); for (LNode n : y.getNodes()) visitNode(n); }
    }
    void visitNode(LNode n) {
      id(n);
      for (LLabel l : n.getLabels()) id(l);
      for (LPort p : n.getPorts()) {
        id(p);
        for (LLabel l : p.getLabels()) id(l);
        for (LEdge e : p.getOutgoingEdges()) visitEdge(e);
        for (LEdge e : p.getIncomingEdges()) visitEdge(e);
      }
      if (n.getNestedGraph() != null) visitGraph(n.getNestedGraph());
    }
    void visitEdge(LEdge e) { if (!ids.containsKey(e)) { id(e); for (LLabel l : e.getLabels()) id(l); } }

    JsonObject dump() {
      // Serialize everything reachable; property references may discover detached elements.
      JsonObject res = new JsonObject();
      for (String k : new String[] {"graphs", "layers", "nodes", "ports", "edges", "labels"}) res.add(k, new JsonObject());
      while (!todo.isEmpty()) {
        Object o = todo.poll();
        String id = ids.get(o);
        JsonObject j = new JsonObject();
        if (o instanceof LGraph) {
          LGraph g = (LGraph) o;
          j.add("parent", ref(g.getParentNode()));
          j.add("size", vec(g.getSize())); j.add("offset", vec(g.getOffset()));
          j.add("padding", pad(g.getPadding().top, g.getPadding().right, g.getPadding().bottom, g.getPadding().left));
          j.add("layerless", refs(g.getLayerlessNodes())); j.add("layers", refs(g.getLayers()));
          j.add("props", props(g));
          res.getAsJsonObject("graphs").add(id, j);
        } else if (o instanceof Layer) {
          Layer y = (Layer) o;
          j.add("graph", ref(y.getGraph())); j.add("size", vec(y.getSize())); j.add("nodes", refs(y.getNodes()));
          j.add("props", props(y));
          res.getAsJsonObject("layers").add(id, j);
        } else if (o instanceof LNode) {
          LNode n = (LNode) o;
          j.add("graph", ref(n.getGraph())); j.add("layer", ref(n.getLayer()));
          j.addProperty("type", n.getType().name());
          j.add("pos", vec(n.getPosition())); j.add("size", vec(n.getSize()));
          j.add("margin", pad(n.getMargin().top, n.getMargin().right, n.getMargin().bottom, n.getMargin().left));
          j.add("padding", pad(n.getPadding().top, n.getPadding().right, n.getPadding().bottom, n.getPadding().left));
          j.add("ports", refs(n.getPorts())); j.add("labels", refs(n.getLabels()));
          j.add("nested", ref(n.getNestedGraph()));
          j.add("props", props(n));
          res.getAsJsonObject("nodes").add(id, j);
        } else if (o instanceof LPort) {
          LPort p = (LPort) o;
          j.add("node", ref(p.getNode())); j.addProperty("side", p.getSide().name());
          j.add("pos", vec(p.getPosition())); j.add("size", vec(p.getSize())); j.add("anchor", vec(p.getAnchor()));
          j.addProperty("explicitAnchor", p.isExplicitlySuppliedPortAnchor());
          j.addProperty("connectedToExternalNodes", p.isConnectedToExternalNodes());
          j.add("margin", pad(p.getMargin().top, p.getMargin().right, p.getMargin().bottom, p.getMargin().left));
          j.add("labels", refs(p.getLabels()));
          j.add("in", refs(p.getIncomingEdges())); j.add("out", refs(p.getOutgoingEdges()));
          j.add("props", props(p));
          res.getAsJsonObject("ports").add(id, j);
        } else if (o instanceof LEdge) {
          LEdge e = (LEdge) o;
          j.add("src", ref(e.getSource())); j.add("tgt", ref(e.getTarget()));
          j.add("bends", chain(e.getBendPoints())); j.add("labels", refs(e.getLabels()));
          j.add("props", props(e));
          res.getAsJsonObject("edges").add(id, j);
        } else if (o instanceof LLabel) {
          LLabel l = (LLabel) o;
          j.addProperty("text", l.getText()); j.add("pos", vec(l.getPosition())); j.add("size", vec(l.getSize()));
          j.add("props", props(l));
          res.getAsJsonObject("labels").add(id, j);
        }
      }
      return res;
    }
    JsonElement ref(Object o) { return o == null ? JsonNull.INSTANCE : new JsonPrimitive(id(o)); }
    JsonArray refs(Collection<?> c) { JsonArray a = new JsonArray(); for (Object o : c) a.add(id(o)); return a; }
    static JsonArray vec(KVector v) { JsonArray a = new JsonArray(); a.add(v.x); a.add(v.y); return a; }
    static JsonArray pad(double t, double r, double b, double l) { JsonArray a = new JsonArray(); a.add(t); a.add(r); a.add(b); a.add(l); return a; }
    static JsonArray chain(KVectorChain c) { JsonArray a = new JsonArray(); for (KVector v : c) a.add(vec(v)); return a; }

    JsonObject props(MapPropertyHolder h) {
      JsonObject j = new JsonObject();
      Map<IProperty<?>, Object> all = h.getAllProperties();
      List<IProperty<?>> keys = new ArrayList<>(all.keySet());
      keys.sort(Comparator.comparing(IProperty::getId));
      for (IProperty<?> k : keys) j.add(k.getId(), val(all.get(k)));
      return j;
    }
    JsonElement val(Object v) {
      if (v == null) return JsonNull.INSTANCE;
      if (v instanceof Boolean) return new JsonPrimitive((Boolean) v);
      if (v instanceof Float) return new JsonPrimitive(((Float) v).doubleValue());
      if (v instanceof Number) return new JsonPrimitive((Number) v);
      if (v instanceof String) { JsonObject o = new JsonObject(); o.addProperty("str", (String) v); return o; }
      if (v instanceof Enum) return new JsonPrimitive(((Enum<?>) v).name());
      if (v instanceof LGraph || v instanceof LNode || v instanceof LPort || v instanceof LEdge || v instanceof LLabel || v instanceof Layer) {
        JsonObject o = new JsonObject(); o.addProperty("ref", id(v)); return o;
      }
      if (v instanceof KVectorChain) { JsonObject o = new JsonObject(); o.add("chain", chain((KVectorChain) v)); return o; }
      if (v instanceof KVector) { JsonObject o = new JsonObject(); o.add("vec", vec((KVector) v)); return o; }
      if (v instanceof ElkPadding) { ElkPadding p = (ElkPadding) v; JsonObject o = new JsonObject(); o.add("pad", pad(p.top, p.right, p.bottom, p.left)); return o; }
      if (v instanceof ElkMargin) { ElkMargin p = (ElkMargin) v; JsonObject o = new JsonObject(); o.add("pad", pad(p.top, p.right, p.bottom, p.left)); return o; }
      if (v instanceof ElkNode) { JsonObject o = new JsonObject(); o.addProperty("elkNode", ((ElkNode) v).getIdentifier()); return o; }
      if (v instanceof ElkPort) { JsonObject o = new JsonObject(); o.addProperty("elkPort", ((ElkPort) v).getIdentifier()); return o; }
      if (v instanceof ElkEdge) { JsonObject o = new JsonObject(); o.addProperty("elkEdge", ((ElkEdge) v).getIdentifier()); return o; }
      if (v instanceof ElkLabel) { ElkLabel l = (ElkLabel) v; JsonObject o = new JsonObject();
        o.addProperty("elkLabel", (l.getParent() instanceof ElkGraphElement && ((ElkGraphElement) l.getParent()).getIdentifier() != null ? ((ElkGraphElement) l.getParent()).getIdentifier() : "") + "#" + ((ElkGraphElement) l.getParent()).getLabels().indexOf(l)); return o; }
      if (v instanceof ILayoutProcessor) { JsonObject o = new JsonObject(); o.addProperty("proc", procName(v)); return o; }
      if (v instanceof Random) {
        try { Field f = Random.class.getDeclaredField("seed"); f.setAccessible(true);
          JsonObject o = new JsonObject(); o.addProperty("random", ((java.util.concurrent.atomic.AtomicLong) f.get(v)).get()); return o;
        } catch (Exception x) { throw new RuntimeException(x); }
      }
      if (v instanceof EnumSet || (v instanceof Set && !((Set<?>) v).isEmpty() && ((Set<?>) v).iterator().next() instanceof Enum)) {
        JsonObject o = new JsonObject(); JsonArray a = new JsonArray();
        List<String> names = new ArrayList<>(); for (Object x : (Set<?>) v) names.add(((Enum<?>) x).name());
        if (v instanceof EnumSet) { /* ordinal order already */ }
        for (String s : names) a.add(s); o.add("set", a); return o;
      }
      if (v instanceof com.google.common.collect.Multimap) v = ((com.google.common.collect.Multimap<?, ?>) v).asMap();
      if (v instanceof Map) {
        JsonObject o = new JsonObject(); JsonArray a = new JsonArray();
        for (Map.Entry<?, ?> e : ((Map<?, ?>) v).entrySet()) { JsonArray p = new JsonArray(); p.add(val(e.getKey())); p.add(val(e.getValue())); a.add(p); }
        o.add("map", a); return o;
      }
      if (v instanceof Collection) {
        JsonObject o = new JsonObject(); JsonArray a = new JsonArray();
        for (Object x : (Collection<?>) v) a.add(val(x));
        o.add(v instanceof Set ? "set" : "list", a); return o;
      }
      if (v instanceof Pair) { JsonObject o = new JsonObject(); JsonArray a = new JsonArray();
        a.add(val(((Pair<?, ?>) v).getFirst())); a.add(val(((Pair<?, ?>) v).getSecond())); o.add("pair", a); return o; }
      if (v instanceof int[]) { JsonObject o = new JsonObject(); JsonArray a = new JsonArray(); for (int x : (int[]) v) a.add(x); o.add("list", a); return o; }
      if (v instanceof double[]) { JsonObject o = new JsonObject(); JsonArray a = new JsonArray(); for (double x : (double[]) v) a.add(x); o.add("list", a); return o; }
      if (v instanceof ElkRectangle && System.getenv("ELK_RECT_FIELDS") != null) {
        // Optional: label cells keep their geometry in ElkRectangles (EndLabelPostprocessor needs it).
        ElkRectangle r = (ElkRectangle) v; JsonObject o = new JsonObject(); o.addProperty("obj", v.getClass().getName());
        JsonObject fs = new JsonObject(); fs.addProperty("x", r.x); fs.addProperty("y", r.y);
        fs.addProperty("width", r.width); fs.addProperty("height", r.height); o.add("fields", fs); return o;
      }
      String cn = v.getClass().getName();
      JsonObject o = new JsonObject(); o.addProperty("obj", cn);
      if (cn.startsWith("org.eclipse.elk.alg.") && !cn.endsWith(".Spacings")) {
        // Processor-private data: serialize the fields (identity-shared objects once).
        Integer seen = objs.get(v);
        if (seen != null) { JsonObject r = new JsonObject(); r.addProperty("objref", seen); return r; }
        objs.put(v, objs.size()); o.addProperty("objid", objs.get(v));
        JsonObject fs = new JsonObject();
        for (Class<?> c = v.getClass(); c != null && c != Object.class; c = c.getSuperclass()) {
          for (Field f : c.getDeclaredFields()) {
            if (Modifier.isStatic(f.getModifiers())) continue;
            try { f.setAccessible(true); fs.add(f.getName(), val(f.get(v))); } catch (Exception x) { fs.addProperty(f.getName(), "?" + x); }
          }
        }
        o.add("fields", fs);
      }
      return o;
    }
    final IdentityHashMap<Object, Integer> objs = new IdentityHashMap<>();
  }
}
