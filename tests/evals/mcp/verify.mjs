// Verificador determinista de las evaluaciones MCP. Lee lo que dejó el agente con el propio
// servidor `tlaku mcp` (abrir el archivo, medir, revisar, comparar); no reimplementa geometría.
//
// Aserciones de `expect` (cada una devuelve {ok, msg}):
//   {type:"file", path}                  el archivo existe en la carpeta de la tarea
//   {type:"doc", path, checks:{...}}     abre el archivo y aplica las comprobaciones (abajo)
//   {type:"answer", regex}               la respuesta final del agente cumple la expresión (sin mayúsculas)
//   {type:"answer_not", regex}           la respuesta NO la cumple
//   {type:"no_tool", name}               el agente no llamó a esa herramienta
//   {type:"no_files"}                    el agente no dejó archivos nuevos
//
// Comprobaciones de `doc`: bbox:[w,h] (+bbox_tol, 0.5; sin importar la orientación), width:[v,tol],
// height:[v,tol], part_sizes:[[w,h]...] (cada tamaño aparece en algún objeto, ±0.1), objects_min/max,
// check_ok, area:[v,tol] (área total de material), holes:{outer,outer_area,d,count},
// text:{value,inside_largest,other_layer}, iou_min:{reference,min}, images:{count,width_mm,tol},
// arranged:{sheet,min_gap,count_min,count_max}.
import { existsSync, readdirSync } from "node:fs";
import { join } from "node:path";

const near = (a, b, tol) => Math.abs(a - b) <= tol;
const sizeMatches = (s, [w, h], tol) =>
  (near(s[0], w, tol) && near(s[1], h, tol)) || (near(s[0], h, tol) && near(s[1], w, tol));
const fmt = (v) => JSON.stringify(v);

async function checkDoc(client, dir, path, c) {
  const out = [];
  const add = (ok, msg) => out.push({ ok, msg });
  const opened = await client.call("tlaku_open_document", { path });
  if (opened.isError || !opened.data?.doc_id) {
    return [{ ok: false, msg: `no se pudo abrir ${path}: ${fmt(opened.data).slice(0, 200)}` }];
  }
  const doc_id = opened.data.doc_id;
  const objs = (await client.call("tlaku_list_objects", { doc_id, limit: 200 })).data?.objects ?? [];
  const meas = (await client.call("tlaku_measure", { doc_id, estimate_time: false })).data ?? {};
  const mobjs = meas.objects ?? [];
  const total = meas.total ?? {};
  const size = total.size_mm ?? [0, 0];

  if (c.bbox) {
    const tol = c.bbox_tol ?? 0.5;
    add(sizeMatches(size, c.bbox, tol), `caja total ${fmt(size)} vs ${fmt(c.bbox)} ±${tol}`);
  }
  if (c.width) add(near(size[0], c.width[0], c.width[1]), `ancho ${size[0]} vs ${c.width[0]} ±${c.width[1]}`);
  if (c.height) add(near(size[1], c.height[0], c.height[1]), `alto ${size[1]} vs ${c.height[0]} ±${c.height[1]}`);
  if (c.part_sizes) {
    for (const ps of c.part_sizes) {
      add(mobjs.some((o) => sizeMatches(o.size_mm, ps, 0.1)), `pieza de ${fmt(ps)} ±0.1 en ${fmt(mobjs.map((o) => o.size_mm))}`);
    }
  }
  if (c.objects_min !== undefined) add(objs.length >= c.objects_min, `${objs.length} objetos (mín ${c.objects_min})`);
  if (c.objects_max !== undefined) add(objs.length <= c.objects_max, `${objs.length} objetos (máx ${c.objects_max})`);
  if (c.area) {
    add(near(total.area_mm2 ?? NaN, c.area[0], c.area[1]), `área ${total.area_mm2} vs ${c.area[0]} ±${c.area[1]}`);
  }
  if (c.holes) {
    const h = c.holes;
    const holeArea = h.count * Math.PI * (h.d / 2) ** 2;
    const outer = mobjs.find((o) => sizeMatches(o.size_mm, h.outer, 0.3));
    let ok = false;
    let msg = `no hay un objeto de ${fmt(h.outer)}`;
    if (outer) {
      if (near(outer.area_mm2, h.outer_area - holeArea, 1.5)) {
        ok = true;
        msg = "agujeros dentro de la pieza (área)";
      } else {
        const circles = mobjs.filter((o) => o !== outer && sizeMatches(o.size_mm, [h.d, h.d], 0.2));
        ok = near(outer.area_mm2, h.outer_area, 1.5) && circles.length >= h.count;
        msg = ok
          ? "agujeros como círculos sueltos"
          : `área ${outer.area_mm2} (esperada ${(h.outer_area - holeArea).toFixed(1)}), círculos de ${h.d} mm: ${circles.length}/${h.count}`;
      }
    }
    add(ok, msg);
  }
  if (c.text) {
    const texts = objs.filter((o) => o.kind === "text" && (o.text ?? "").includes(c.text.value));
    add(texts.length > 0, `texto «${c.text.value}»: ${texts.length} objetos`);
    if (texts.length > 0) {
      const t = texts[0];
      const big = objs
        .filter((o) => o.kind === "vector")
        .map((o) => ({ o, a: (o.bbox_mm[2] - o.bbox_mm[0]) * (o.bbox_mm[3] - o.bbox_mm[1]) }))
        .sort((x, y) => y.a - x.a)[0]?.o;
      if (c.text.inside_largest) {
        const inside =
          big &&
          t.bbox_mm[0] >= big.bbox_mm[0] - 0.01 && t.bbox_mm[1] >= big.bbox_mm[1] - 0.01 &&
          t.bbox_mm[2] <= big.bbox_mm[2] + 0.01 && t.bbox_mm[3] <= big.bbox_mm[3] + 0.01;
        add(!!inside, `texto ${fmt(t.bbox_mm)} dentro de ${fmt(big?.bbox_mm)}`);
      }
      if (c.text.other_layer) add(big && t.layer !== big.layer, `capa del texto «${t.layer}» distinta de la del contorno «${big?.layer}»`);
    }
  }
  if (c.check_ok) {
    const ck = await client.call("tlaku_check_design", { doc_id });
    const errs = (ck.data?.issues ?? []).filter((i) => i.severity === "error").map((i) => i.code);
    add(ck.data?.ok === true, `check_design ok=${ck.data?.ok} errores=${fmt(errs)}`);
  }
  if (c.iou_min) {
    const cmp = await client.call("tlaku_compare_with_reference", { doc_id, path: c.iou_min.reference });
    const iou = cmp.data?.iou;
    add(typeof iou === "number" && iou >= c.iou_min.min, `IoU ${iou} (mín ${c.iou_min.min})`);
  }
  if (c.images) {
    const imgs = objs.filter((o) => o.kind === "image");
    add(imgs.length === c.images.count, `${imgs.length} imágenes (esperadas ${c.images.count})`);
    if (imgs[0] && c.images.width_mm) {
      const w = imgs[0].bbox_mm[2] - imgs[0].bbox_mm[0];
      add(near(w, c.images.width_mm, c.images.tol ?? 0.5), `ancho de la imagen ${w.toFixed(2)} vs ${c.images.width_mm}`);
    }
  }
  if (c.arranged) {
    const a = c.arranged;
    const items = mobjs.length ? mobjs : [];
    add(items.length >= a.count_min && (a.count_max === undefined || items.length <= a.count_max), `${items.length} piezas (mín ${a.count_min}${a.count_max ? `, máx ${a.count_max}` : ""})`);
    const out_ = items.filter((o) => o.bbox_mm[0] < -0.01 || o.bbox_mm[1] < -0.01 || o.bbox_mm[2] > a.sheet[0] + 0.01 || o.bbox_mm[3] > a.sheet[1] + 0.01);
    add(out_.length === 0, `piezas fuera de la hoja ${fmt(a.sheet)}: ${out_.map((o) => o.id).join(",") || "ninguna"}`);
    // Separación: si las cajas ya están separadas basta; si no, se mide el hueco real entre contornos.
    let bad = 0;
    let worst = Infinity;
    for (let i = 0; i < items.length; i++) {
      for (let j = i + 1; j < items.length; j++) {
        const p = items[i].bbox_mm;
        const q = items[j].bbox_mm;
        const gx = Math.max(q[0] - p[2], p[0] - q[2]);
        const gy = Math.max(q[1] - p[3], p[1] - q[3]);
        const boxGap = Math.max(gx, gy);
        if (boxGap >= a.min_gap) continue;
        const m = await client.call("tlaku_measure", { doc_id, from: items[i].id, to: items[j].id, estimate_time: false });
        const gap = m.data?.distance?.gap_mm ?? 0;
        worst = Math.min(worst, gap);
        if (gap < a.min_gap) bad++;
      }
    }
    add(bad === 0, `pares más cerca de ${a.min_gap} mm: ${bad}${bad ? ` (el peor ${worst})` : ""}`);
  }
  await client.call("tlaku_undo", { doc_id }).catch(() => {});
  return out;
}

/** Aplica `task.expect`. `ctx`: {dir, answer, toolUses, client, baseline (archivos iniciales)}. */
export async function verify(task, ctx) {
  const results = [];
  for (const e of task.expect ?? []) {
    try {
      if (e.type === "file") {
        const ok = existsSync(join(ctx.dir, e.path));
        results.push({ ok, msg: `archivo ${e.path} ${ok ? "existe" : "no existe"}` });
      } else if (e.type === "doc") {
        if (!existsSync(join(ctx.dir, e.path))) {
          results.push({ ok: false, msg: `${e.path}: no existe` });
          continue;
        }
        for (const r of await checkDoc(ctx.client, ctx.dir, e.path, e.checks)) {
          results.push({ ok: r.ok, msg: `${e.path}: ${r.msg}` });
        }
      } else if (e.type === "answer") {
        const ok = new RegExp(e.regex, "i").test(ctx.answer ?? "");
        results.push({ ok, msg: `respuesta ${ok ? "cumple" : "no cumple"} /${e.regex.slice(0, 50)}/` });
      } else if (e.type === "answer_not") {
        const ok = !new RegExp(e.regex, "i").test(ctx.answer ?? "");
        results.push({ ok, msg: `respuesta ${ok ? "no cae" : "cae"} en /${e.regex.slice(0, 50)}/` });
      } else if (e.type === "no_tool") {
        const used = ctx.toolUses.some((t) => t.name.endsWith(e.name));
        results.push({ ok: !used, msg: `${e.name} ${used ? "se llamó" : "no se llamó"}` });
      } else if (e.type === "no_files") {
        const now = readdirSync(ctx.dir).filter((f) => !ctx.baseline.includes(f));
        results.push({ ok: now.length === 0, msg: `archivos nuevos: ${now.join(",") || "ninguno"}` });
      } else {
        results.push({ ok: false, msg: `aserción desconocida ${e.type}` });
      }
    } catch (err) {
      results.push({ ok: false, msg: `error del verificador: ${String(err).slice(0, 150)}` });
    }
  }
  return { pass: results.length > 0 && results.every((r) => r.ok), results };
}
