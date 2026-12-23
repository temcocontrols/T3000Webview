import "../../../src/lib/t3-hvac/Hvac";

import { afterEach, beforeAll, describe, expect, it } from "vitest";

import ReactDataOpt from "../../../src/lib/t3-hvac/Opt/Data/DataOpt";
import ReactT3Gv from "../../../src/lib/t3-hvac/Data/T3Gv";
import ReactDocument from "../../../src/lib/t3-hvac/Basic/B.Document";
import ReactStyleConstant from "../../../src/lib/t3-hvac/Data/Constant/StyleConstant";
import ReactBasic from "../../../src/lib/t3-hvac/Data/Instance/Basic";
import ReactShape from "../../../src/lib/t3-hvac/Data/Instance/Shape";
import { initializeInstance as initializeReactInstance } from "../../../src/lib/t3-hvac/Data/Instance/Instance";

/**
 * Symbol fill, stroke, and opacity values are drawing data. Opening a drawing must not
 * turn those values into markup that runs in the webview page.
 *
 * The load path is the one the designer uses: the drawing record is seeded into the
 * engine store, InitDataStore revives each SvgSymbol with plainToInstance, and
 * CreateShape paints it. A color is hostile when that paint inserts an element whose
 * error or load handler runs, or leaves such a handler on the live tree.
 */

const FLAG = "__t3SymbolColorXss";

/** Closes the color attribute and adds an SVG image whose error handler sets FLAG. */
function breakout(flag: string): string {
  return `#fff"/><image href="x" onerror="window.${flag}=1"/><g fill="#fff`;
}

interface Engine {
  name: string;
  DataOpt: any;
  T3Gv: any;
  Document: any;
  StyleConstant: any;
  /** The same registry hook `T3Opt.InitializeDocument` runs before it revives stored symbols. */
  registerShapes: () => void;
  /** Writes one stored object the way this engine's document load reads it back. */
  stageStoredObject: (stored: unknown) => void;
  clearStore: () => void;
}

const engines: Engine[] = [
  {
    name: "t3-hvac (React designer)",
    DataOpt: ReactDataOpt,
    T3Gv: ReactT3Gv,
    Document: ReactDocument,
    StyleConstant: ReactStyleConstant,
    registerShapes: () => initializeReactInstance(ReactBasic, ReactShape),
    stageStoredObject: (stored) => {
      ReactDataOpt.ClearDocument();
      ReactDataOpt.SeedDocument({ dataStore: { storedObjects: [stored] } });
    },
    clearStore: () => ReactDataOpt.ClearDocument(),
  },
];

function styleRecord(fill: string, stroke: string, fillOpacity: unknown = 1, strokeOpacity: unknown = 1) {
  return {
    Line: {
      Paint: { Color: stroke, Opacity: strokeOpacity },
      Thickness: 1,
    },
    Fill: {
      Paint: {
        Color: fill,
        Opacity: fillOpacity,
        FillType: 1,
        EndColor: "#FFFFFF",
        EndOpacity: 1,
        GradientFlags: 0,
      },
    },
  };
}

/**
 * Loads one symbol the way a saved drawing is restored, then paints it into the page.
 */
function paintSymbol(engine: Engine, symbol: Record<string, unknown>): Element {
  const stored = {
    ID: 1,
    Type: "BaseDrawObject",
    IsPersisted: true,
    Data: {
      Type: "BaseDrawObject",
      DrawingObjectBaseClass: 0,
      ShapeType: "SvgSymbol",
      flags: 0,
      DataID: -1,
      extraflags: 0,
      RotationAngle: 0,
      Frame: { x: 10, y: 10, width: 80, height: 80 },
      InitialGroupBounds: { x: 0, y: 0, width: 40, height: 40 },
      drawSetting: {},
      colorchanges: 0,
      ...symbol,
    },
  };

  engine.stageStoredObject(stored);
  engine.DataOpt.InitDataStore();

  const revived = engine.T3Gv.stdObj.storedObjects[0].Data;
  const host = document.createElement("div");
  host.id = `hvac-symbol-host-${engine.name.replace(/\W+/g, "-")}`;
  document.body.appendChild(host);

  const svgDocument = new engine.Document(`#${host.id}`, []);
  const container = revived.CreateShape(svgDocument, false);
  const node = container.DOMElement() as Element;
  document.body.appendChild(node);
  return node;
}

/** True when the color was parsed as markup that can run, or already ran. */
function colorBecameScript(root: Element, flag: string): boolean {
  if ((window as unknown as Record<string, unknown>)[flag] === 1) {
    return true;
  }
  return root.querySelector("[onerror],[onload],[onclick],[onfocus]") !== null;
}

function paintedFill(root: Element, color: string): boolean {
  return [...root.querySelectorAll("[fill]")].some(
    (element) => (element.getAttribute("fill") || "").toLowerCase() === color.toLowerCase()
  );
}

function paintedStroke(root: Element, color: string): boolean {
  return [...root.querySelectorAll("[stroke]")].some(
    (element) => (element.getAttribute("stroke") || "").toLowerCase() === color.toLowerCase()
  );
}

describe.each(engines)("HVAC symbol colors stay data — $name", (engine) => {
  beforeAll(() => {
    engine.registerShapes();
  });

  afterEach(() => {
    document.body.replaceChildren();
    delete (window as unknown as Record<string, unknown>)[FLAG];
    engine.clearStore();
  });

  it("paints a normal LED fill color and does not run script", () => {
    const root = paintSymbol(engine, {
      uniType: "Led",
      drawSetting: { fillColor: "#01c16e" },
      StyleRecord: styleRecord("#01c16e", "#000000"),
    });

    expect(colorBecameScript(root, FLAG)).toBe(false);
    expect(paintedFill(root, "#01c16e")).toBe(true);
  });

  it("does not run script from a fill color on a boiler symbol", async () => {
    const root = paintSymbol(engine, {
      uniType: "Boiler",
      drawSetting: { fillColor: breakout(FLAG) },
      StyleRecord: styleRecord("#659dc5", "#000000"),
    });
    await new Promise((resolve) => setTimeout(resolve, 30));

    expect(colorBecameScript(root, FLAG)).toBe(false);
  });

  it("does not run script from a fill color stored in the symbol draw setting", async () => {
    const root = paintSymbol(engine, {
      uniType: "Led",
      drawSetting: { fillColor: breakout(FLAG) },
      StyleRecord: styleRecord("#01c16e", "#000000"),
    });
    await new Promise((resolve) => setTimeout(resolve, 30));

    expect(colorBecameScript(root, FLAG)).toBe(false);
  });

  it("does not run script from a fill color stored in the style record", async () => {
    const root = paintSymbol(engine, {
      uniType: "Led",
      colorchanges: engine.StyleConstant.ColorFilters.NCFill,
      StyleRecord: styleRecord(breakout(FLAG), "#000000"),
    });
    await new Promise((resolve) => setTimeout(resolve, 30));

    expect(colorBecameScript(root, FLAG)).toBe(false);
  });

  it("does not run script from a stroke color stored in the style record", async () => {
    const root = paintSymbol(engine, {
      uniType: "Pump",
      colorchanges: engine.StyleConstant.ColorFilters.NCLine,
      StyleRecord: styleRecord("#659dc5", breakout(FLAG)),
    });
    await new Promise((resolve) => setTimeout(resolve, 30));

    expect(colorBecameScript(root, FLAG)).toBe(false);
  });

  it("paints a normal pump stroke color", () => {
    const root = paintSymbol(engine, {
      uniType: "Pump",
      colorchanges: engine.StyleConstant.ColorFilters.NCLine,
      StyleRecord: styleRecord("#659dc5", "#112233"),
    });

    expect(colorBecameScript(root, FLAG)).toBe(false);
    expect(paintedStroke(root, "#112233")).toBe(true);
  });

  it("does not run script from a fill opacity stored in the style record", async () => {
    const root = paintSymbol(engine, {
      uniType: "Led",
      StyleRecord: styleRecord("#01c16e", "#000000", breakout(FLAG), 1),
    });
    await new Promise((resolve) => setTimeout(resolve, 30));

    expect(colorBecameScript(root, FLAG)).toBe(false);
  });

  it("does not run script from a stroke opacity stored in the style record", async () => {
    const root = paintSymbol(engine, {
      uniType: "Test1",
      StyleRecord: styleRecord("#ffffff", "#000000", 1, breakout(FLAG)),
    });
    await new Promise((resolve) => setTimeout(resolve, 30));

    expect(colorBecameScript(root, FLAG)).toBe(false);
  });

  it("still paints a transparent fill when opacity is a fraction", () => {
    const root = paintSymbol(engine, {
      uniType: "Led",
      StyleRecord: styleRecord("#01c16e", "#000000", 0.4, 1),
    });

    expect(colorBecameScript(root, FLAG)).toBe(false);
    expect(root.querySelector("[fill-opacity]")?.getAttribute("fill-opacity")).toBe("0.4");
  });
});
