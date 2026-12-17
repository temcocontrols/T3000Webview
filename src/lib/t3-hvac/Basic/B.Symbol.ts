

import T3Svg from "../Util/T3Svg"
import Element from './B.Element'
import BConstant from './B.Constant'
import Instance from '../Data/Instance/Instance'
import $ from 'jquery'
import LogUtil from "../Util/LogUtil"
import ToolSvgData from "../Opt/Tool/ToolSvgData"
// import { TouchSwipe } from "quasar"
// Placeholder: Quasar TouchSwipe not used in React
const TouchSwipe: any = {};

/**
 * Represents an SVG symbol element that supports dynamic modification and placeholder replacement.
 *
 * This class provides methods to create an SVG container element (including its shape element),
 * dynamically update the symbol's appearance by setting its fill and stroke properties (colors, opacities,
 * gradients, textures, etc.), and rebuild the symbol based on predefined placeholders in an SVG source.
 *
 * @remarks
 * The class works by first creating an SVG element via the CreateElement method, setting an SVG source
 * with placeholders via SetSymbolSource, and then updating these placeholders with concrete values using
 * various setter methods (e.g., SetFillColor, SetStrokeColor, SetStrokeWidth, etc.). The placeholders are
 * formatted strings that tie into default and dynamic values to ensure consistent, customizable rendering.
 *
 * @example
 * ```typescript
 * // Create an instance of Symbol and initialize with an SVG container element
 * const symbol = new Symbol();
 * const svgContainer = symbol.CreateElement({  element data  }, 'customType');
 *
 * // Set an SVG source containing placeholders for fill and stroke colors
 * const svgSource = `<g>
 *   <rect x="0" y="0" width="100" height="100" fill="##FillColor" stroke="##LineColor" stroke-width="##LineThick"/>
 * </g>`;
 * symbol.SetSymbolSource(svgSource);
 *
 * // Update the symbol's fill and stroke properties
 * symbol.SetFillColor('#FF5733', false);
 * symbol.SetStrokeColor('#3333FF', false);
 * symbol.SetStrokeWidth(3);
 *
 * // Optionally set transparency settings
 * symbol.SetFillOpacity(0.7);
 * symbol.SetStrokeOpacity(0.9);
 *
 * // The symbol is now updated and can be added to the DOM accordingly
 * ```
 *
 * @public
 */
class Symbol extends Element {

  public shapeElem: any;
  public fillColors: any;
  public lineColors: any;
  public lineWidths: any;
  public solidFills: any;
  public fillTrans: any;
  public lineTrans: any;
  public strokeColors: any;
  public srcSymbolSvg: any;
  public svgContent: any;
  public symbolName: string;
  public drawSetting: any;

  constructor() {
    super()
  }

  /**
   * Creates a new SVG element for the symbol
   * @param element - The element to create
   * @param type - The element type
   * @returns The created SVG object
   */
  CreateElement(element, type) {
    this.svgObj = new T3Svg.Container(T3Svg.create('g'));
    this.shapeElem = new T3Svg.Container(T3Svg.create('g'));
    this.svgObj.add(this.shapeElem);
    this.InitElement(element, type);
    this.fillColors = [];
    this.lineColors = [];
    this.lineWidths = [];
    this.solidFills = [];
    this.fillTrans = [];
    this.lineTrans = [];
    this.srcSymbolSvg = '';
    this.strokeColors = [];
    return this.svgObj;
  }

  InitSymbolSource() {
    var source = this.GetSymbolSource();
    var className = "object-svg";

    if (this.drawSetting) {
      if (this.drawSetting.active && this.drawSetting.inAlarm) {
        className = `${className} active in-alarm`;
      }
      else if (this.drawSetting.active) {
        className = `${className} active`;
      }
      else if (this.drawSetting.inAlarm) {
        className = `${className} in-alarm`;
      }
    }

    if (className !== "") {
      const newGSvg =
        `
          <g class="${className}">
                    ${source}
          </g>
        `;
      source = newGSvg;
    }

    if (this.drawSetting && this.drawSetting.fillColor) {
      this.SetSymbolSource(source);
      this.SetFillColor(this.drawSetting.fillColor, true);
    }
    else {
      this.SetSymbolSource(source);
      this.RebuildSymbol();
    }
  }

  GetSymbolSource(source?: string) {
    if (source === undefined || source === null || source === '') {
      return ToolSvgData.GetSvgDataString(this.symbolName);
    }

    return source;
  }

  /**
   * Sets the SVG source for the symbol and processes placeholders
   * @param source - The SVG source string
   */
  SetSymbolSource(source: string) {
    this.srcSymbolSvg = source;
    this.fillColors = Symbol.GetPlaceholders(BConstant.Placeholder.FillColor, source);
    this.lineColors = Symbol.GetPlaceholders(BConstant.Placeholder.LineColor, source);
    this.lineWidths = Symbol.GetPlaceholders(BConstant.Placeholder.LineThick, source);
    this.solidFills = Symbol.GetPlaceholders(BConstant.Placeholder.SolidFill, source);
    this.fillTrans = Symbol.GetPlaceholders(BConstant.Placeholder.FillTrans, source);
    this.lineTrans = Symbol.GetPlaceholders(BConstant.Placeholder.LineTrans, source);
    this.strokeColors = Symbol.GetPlaceholders(BConstant.Placeholder.StrokeColor, source);

    if (source) {
      source = source.replace(/fill-opacity="[\d.]*"/g, '').replace(/stroke-opacity="[\d.]*"/g, '');

      const fillTransPlaceholder = Symbol.CreatePlaceholder(
        BConstant.Placeholder.FillTrans,
        BConstant.PlaceholderDefault[BConstant.Placeholder.FillTrans]
      );

      source = source.replace(
        new RegExp('fill="##FillColor', 'g'), 'fill-opacity="' + fillTransPlaceholder + '" fill="##FillColor'
      );

      this.fillTrans = Symbol.GetPlaceholders(BConstant.Placeholder.FillTrans, source);

      const lineTransPlaceholder = Symbol.CreatePlaceholder(
        BConstant.Placeholder.LineTrans,
        BConstant.PlaceholderDefault[BConstant.Placeholder.LineTrans]
      );

      source = source.replace(
        new RegExp('stroke="##LineColor', 'g'), 'stroke-opacity="' + lineTransPlaceholder + '" stroke="##LineColor'
      ).replace(
        new RegExp('fill="##LineColor', 'g'), 'fill-opacity="' + lineTransPlaceholder + '" fill="##LineColor'
      );

      this.lineTrans = Symbol.GetPlaceholders(BConstant.Placeholder.LineTrans, source);
      this.srcSymbolSvg = source;
    }

    // this.RebuildSymbol();
  }

  /**
   * Rebuilds the symbol with current properties by replacing placeholders
   * in the SVG source and adding the elements to the DOM
   */
  RebuildSymbol() {
    // Only the built-in template is parsed as markup. Placeholder values come from drawing
    // data, so they are written into the parsed attributes with setAttribute, never spliced
    // into the string handed to DOMParser.
    const template = `<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink'>${this.srcSymbolSvg}</svg>`;
    const parser: any = new DOMParser();

    this.shapeElem.clear();
    this.svgObj.clear();
    this.svgObj.add(this.shapeElem);

    parser.async = false;
    const root = parser.parseFromString(template, 'text/xml').documentElement;

    Symbol.ApplyPlaceholders(root, [
      this.fillColors,
      this.lineColors,
      this.lineWidths,
      this.solidFills,
      this.fillTrans,
      this.lineTrans,
      this.strokeColors
    ]);

    let element = root.firstChild;

    while (element) {
      this.shapeElem.node.appendChild(this.svgObj.node.ownerDocument.importNode(element, true));
      element = element.nextSibling;
    }

    this.svgContent = new XMLSerializer().serializeToString(root);
  }

  /**
   * Returns the element to be scaled
   * @returns The shape element for scaling
   */
  GetScaleElement() {
    return this.shapeElem;
  }

  /**
   * Sets the fill color for all fill placeholders in the symbol
   * @param color - The fill color to set
   * @param skipClear - Whether to skip clearing existing color data
   */
  SetFillColor(color: string, skipClear: boolean) {
    LogUtil.Debug('= B.Symbol SetFillColor | color,skipClear', color, skipClear);
    let updated = false;
    const safeColor = Symbol.SanitizeColor(color);

    if (!skipClear) {
      this.ClearColorData(true);
    }

    for (let i = 0; i < this.fillColors.length; i++) {
      this.fillColors[i].val = safeColor ?? Symbol.ParsePlaceholder(this.fillColors[i].placeholder, BConstant.Placeholder.FillColor);
      updated = true;
    }

    if (safeColor && safeColor.startsWith('#')) {
      for (let i = 0; i < this.solidFills.length; i++) {
        this.solidFills[i].val = safeColor;
        updated = true;
      }
    }

    if (updated) {
      this.RebuildSymbol();
    }
  }

  /**
   * Sets a texture fill for the symbol
   * @param patternData - The pattern data for the texture fill
   */
  SetTextureFill(patternData) {
    Instance.Basic.Element.SetTextureFill.call(this, patternData);
    const currentFill = this.svgObj.attr('fill');
    this.svgObj.attr('fill', '');

    if (this.fillPatternData && this.fillPatternData.patternElem) {
      this.svgObj.remove(this.fillPatternData.patternElem);
      this.SetFillColor(currentFill, true);
      this.svgObj.add(this.fillPatternData.patternElem, 0);
    }
  }

  /**
   * Sets a gradient fill for the symbol
   * @param gradientData - The gradient data for the fill
   */
  SetGradientFill(gradientData) {
    Instance.Basic.Element.SetGradientFill.call(this, gradientData);
    const currentFill = this.svgObj.attr('fill');
    this.svgObj.attr('fill', '');

    if (this.fillGradientData && this.fillGradientData.gradientElem) {
      this.svgObj.remove(this.fillGradientData.gradientElem);
      this.SetFillColor(currentFill, true);
      this.svgObj.add(this.fillGradientData.gradientElem, 0);
    }
  }

  /**
   * Sets the stroke color for all line placeholders in the symbol
   * @param color - The stroke color to set
   * @param skipClear - Whether to skip clearing existing color data
   */
  SetStrokeColor(color: string, skipClear: boolean) {
    if (!skipClear) {
      this.ClearColorData(false);
    }

    const safeColor = Symbol.SanitizeColor(color);

    for (let i = 0; i < this.strokeColors.length; i++) {
      this.strokeColors[i].val = safeColor ?? Symbol.ParsePlaceholder(this.strokeColors[i].placeholder, BConstant.Placeholder.StrokeColor);
    }

    if (this.strokeColors.length) {
      this.RebuildSymbol();
    }
  }

  /**
   * Sets a texture stroke for the symbol
   * @param patternData - The pattern data for the texture stroke
   */
  SetTextureStroke(patternData) {
    Instance.Basic.Element.SetTextureStroke.call(this, patternData);
    const currentStroke = this.svgObj.attr('stroke');
    this.svgObj.attr('stroke', '');

    if (this.strokePatternData && this.strokePatternData.patternElem) {
      this.svgObj.remove(this.strokePatternData.patternElem);
      this.SetStrokeColor(currentStroke, true);
      this.svgObj.add(this.strokePatternData.patternElem, 0);
    }
  }

  /**
   * Sets a gradient stroke for the symbol
   * @param gradientData - The gradient data for the stroke
   */
  SetGradientStroke(gradientData) {
    Instance.Basic.Element.SetGradientStroke.call(this, gradientData);
    const currentStroke = this.svgObj.attr('stroke');
    this.svgObj.attr('stroke', '');

    if (this.strokeGradientData && this.strokeGradientData.gradientElem) {
      this.svgObj.remove(this.strokeGradientData.gradientElem);
      this.SetStrokeColor(currentStroke, true);
      this.svgObj.add(this.strokeGradientData.gradientElem, 0);
    }
  }

  /**
   * Sets the stroke width for all line width placeholders in the symbol
   * @param width - The stroke width to set
   */
  SetStrokeWidth(width: string | number) {
    if (isNaN(Number(width))) {
      width = Number(Symbol.ParsePlaceholder(width as string, BConstant.Placeholder.LineThick));
    }

    for (let i = 0; i < this.lineWidths.length; i++) {
      this.lineWidths[i].val = width;
    }

    if (this.lineWidths.length) {
      this.RebuildSymbol();
    }
  }

  /**
   * Sets the fill opacity for all fill transparency placeholders in the symbol
   * @param opacity - The fill opacity to set (0-1)
   */
  SetFillOpacity(opacity: number) {
    const safeOpacity = Symbol.SanitizeNumber(opacity);

    for (let i = 0; i < this.fillTrans.length; i++) {
      this.fillTrans[i].val = safeOpacity ?? Symbol.ParsePlaceholder(this.fillTrans[i].placeholder, BConstant.Placeholder.FillTrans);
    }

    if (this.fillTrans.length) {
      this.RebuildSymbol();
    }
  }

  /**
   * Sets the stroke opacity for all line transparency placeholders in the symbol
   * @param opacity - The stroke opacity to set (0-1)
   */
  SetStrokeOpacity(opacity: number) {
    const safeOpacity = Symbol.SanitizeNumber(opacity);

    for (let i = 0; i < this.lineTrans.length; i++) {
      this.lineTrans[i].val = safeOpacity ?? Symbol.ParsePlaceholder(this.lineTrans[i].placeholder, BConstant.Placeholder.LineTrans);
    }

    if (this.lineTrans.length) {
      this.RebuildSymbol();
    }
  }

  /**
   * Sets the stroke pattern
   * @param event - The event data for the stroke pattern
   */
  SetStrokePattern(event) {
  }

  SetAttributes(strokeColor: string) {
    this.svgObj.attr('background-color', strokeColor);
    this.shapeElem.attr('background-color', strokeColor);
    // this.ClearColorData(false);
  }

  GetSvgSymbol() {
    return this.svgContent;
  }

  SetInActive(inActive: boolean) { }

  SetDrawSetting(drawSetting: any) {
    this.drawSetting = drawSetting;
    LogUtil.Debug('= B.Symbol SetDrawSetting Input/Output drawSetting', drawSetting);
  }

  RefreshDrawSetting() {
    // this.srcSymbolSvg=ToolSvgData.BoilerSvgData();
    LogUtil.Debug('= B.Symbol RefreshDrawSetting src-symbol-svg', this.srcSymbolSvg);
    this.InitSymbolSource();
  }

  SetSymbolName(symbolName: string) {
    this.symbolName = symbolName;
  }

  /**
   * Creates a placeholder string with the specified type and default value
   * @param placeholderType - The type of placeholder
   * @param defaultValue - The default value for the placeholder
   * @returns The created placeholder string
   */
  static CreatePlaceholder(placeholderType: string, defaultValue: string = ''): string {
    return `${placeholderType}=${defaultValue}${BConstant.Placeholder.Terminator}`;
  }

  /**
   * Parses the value from a placeholder string
   * @param placeholder - The placeholder string to parse
   * @param placeholderType - The type of placeholder
   * @returns The parsed value from the placeholder
   */
  static ParsePlaceholder(placeholder: string, placeholderType: string): string {
    const startIndex = placeholder.indexOf('=') + 1;
    const endIndex = placeholder.lastIndexOf(BConstant.Placeholder.Terminator);
    let defaultValue = BConstant.PlaceholderDefault[placeholderType];

    if (startIndex > 0 && endIndex > startIndex) {
      defaultValue = placeholder.slice(startIndex, endIndex);
    }

    return defaultValue;
  }

  /**
   * Gets all placeholders of a specific type from a source string
   * @param placeholderType - The type of placeholder to search for
   * @param source - The source string to search in
   * @returns Array of placeholders with their values
   */
  static GetPlaceholders(placeholderType: string, source: string) {
    const placeholders = [];
    if (!source) return placeholders;

    try {
      const matches = source.match(new RegExp(`${placeholderType}.*?##`, 'g'));
      if (matches) {
        for (let i = 0; i < matches.length; i++) {
          placeholders.push({
            placeholder: matches[i],
            val: Symbol.ParsePlaceholder(matches[i], placeholderType)
          });
        }
      }
    }
    catch (e) {
      LogUtil.Error("= b.Symbol: GetPlaceholders/ Error getting placeholders:", e);
    }

    return placeholders;
  }

  /**
   * Replaces all placeholders in the source string with their values
   * @param placeholders - Array of placeholders with their values
   * @param source - The source string with placeholders
   * @returns The source string with placeholders replaced by their values
   */
  static ReplacePlaceholder(placeholders, source) {
    let result = source;
    if (!source) return result;

    for (let i = 0; i < placeholders.length; i++) {
      result = result.split(placeholders[i].placeholder).join(String(placeholders[i].val));
    }

    return result;
  }

  /**
   * Replaces placeholders inside the attribute values of an already parsed SVG tree.
   * Values are assigned with setAttribute, so they can never add elements or attributes.
   * @param root - The parsed SVG root element
   * @param placeholderGroups - Lists of placeholders with their values
   */
  static ApplyPlaceholders(root: Element, placeholderGroups: any[][]) {
    if (!root) return;

    const elements = [root, ...Array.from(root.getElementsByTagName('*'))];

    for (const element of elements) {
      for (const attribute of Array.from(element.attributes)) {
        if (attribute.value.indexOf(BConstant.Placeholder.Terminator) === -1) continue;

        let value = attribute.value;
        for (const placeholders of placeholderGroups) {
          value = Symbol.ReplacePlaceholder(placeholders || [], value);
        }

        if (value !== attribute.value) {
          element.setAttributeNS(attribute.namespaceURI, attribute.name, value);
        }
      }
    }
  }

  /**
   * Accepts only plain SVG paint values (hex, rgb()/rgba(), hsl()/hsla(), a keyword such as a
   * color name or "none", or a local url(#id) reference).
   * @param color - The candidate color
   * @returns The trimmed color, or null when it is not a recognised color value
   */
  static SanitizeColor(color: unknown): string | null {
    if (typeof color !== 'string') return null;

    const value = color.trim();
    if (/^(#[0-9a-f]{3,8}|(rgba?|hsla?)\([\d\s.,%+-]*\)|url\(#[\w.-]+\)|[a-z]+)$/i.test(value)) {
      return value;
    }

    return null;
  }

  /**
   * @param value - The candidate number
   * @returns The value as a finite number, or null when it is not one
   */
  static SanitizeNumber(value: unknown): number | null {
    if (typeof value !== 'number' && typeof value !== 'string') return null;
    if (typeof value === 'string' && value.trim() === '') return null;

    const num = Number(value);
    return Number.isFinite(num) ? num : null;
  }
}

export default Symbol
