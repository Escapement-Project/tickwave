var T="--tickwave-chart-height",D="--tickwave-chart-readout-lines";var S=Math.round(13*1.45*1e4)/1e4,m=":where(tickwave-chart:not(:defined):not([hidden]))";function p(){return`${m} { display: block; }
${m}::before { content: ""; display: block; height: var(${T}, 330px); }
:where(tickwave-chart[readout="below"]:not(:defined):not([hidden]))::after { content: ""; display: block;
  height: calc(var(${D}, 0) * ${S}px); }
`}var O={"--tickwave-summary-padding":"8px 10px 8px 14px","--tickwave-summary-gap":"2px 12px","--tickwave-summary-border-width":"1px","--tickwave-summary-border-color":"var(--hair, GrayText)","--tickwave-summary-background":"var(--surface, Canvas)","--tickwave-summary-radius":"10px","--tickwave-title-size":"1em","--tickwave-facts-size":"13px","--tickwave-open-button-size":"13px","--tickwave-open-button-padding":"3px 9px","--tickwave-open-button-height":"26px"},o=e=>`var(${e}, ${O[e]})`,A="color: var(--ink, CanvasText); font-family: var(--font-text, system-ui, sans-serif); font-size: 14px; line-height: 1.4;",u=`display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; gap: ${o("--tickwave-summary-gap")};
  padding: ${o("--tickwave-summary-padding")}; background: ${o("--tickwave-summary-background")};
  border-style: solid; border-width: ${o("--tickwave-summary-border-width")}; border-color: ${o("--tickwave-summary-border-color")};
  border-radius: ${o("--tickwave-summary-radius")};`,f=`grid-row: 1; grid-column: 1; font-weight: 600; overflow-wrap: anywhere; font-size: ${o("--tickwave-title-size")};`,w=`grid-row: 2; grid-column: 1; color: var(--ink-2, GrayText); font-size: ${o("--tickwave-facts-size")}; min-height: 1lh;`,d=`grid-row: 1 / 3; grid-column: 2; box-sizing: border-box; font-size: ${o("--tickwave-open-button-size")}; line-height: 1.2;
  padding: ${o("--tickwave-open-button-padding")}; min-height: ${o("--tickwave-open-button-height")};`,r=["Open","Close"],_=`
.summary { flex: none; ${u} }
:host([open]) .summary { border-bottom-left-radius: 0; border-bottom-right-radius: 0; }
.summary .title { ${f} }
.summary .facts { ${w} }
.summary .actions { position: relative; grid-row: 1 / 3; grid-column: 2; display: flex; gap: 6px; align-items: center; }
.summary .toggle { ${d} }
/* A download is a link that looks like the Open button: its box and its metrics. */
.summary .download { ${d} display: inline-flex; align-items: center; color: var(--ink, CanvasText); text-decoration: none;
  border: 1px solid var(--rule, GrayText); border-radius: 6px; }
.summary .download:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.summary .toggle::before { content: "${r[0]}"; }
.summary .toggle::after { content: "${r[1]}"; }
.summary .toggle::before, .summary .toggle::after { display: block; height: 0; overflow: hidden; visibility: hidden; }
`,h=(e="")=>`:where(tickwave-view${e}:not(:defined):not([hidden]))`,i=h();function g(){let e=o("--tickwave-open-button-padding"),t=(n,a,k)=>{let l=a.map(E=>`${E}\\200F `).join(""),x=2*(a.length+1)+6*a.length;return`${h(n)}::after { content: "${l}${r[0]}\\A ${l}${r[1]}"; white-space: pre;
  display: grid; grid-template-columns: max-content ${x}px; border-style: solid; border-color: transparent;
  border-width: ${e}; ${k}border-top-width: 0; border-bottom-width: 0; padding-top: 0; padding-bottom: 0;
  min-height: 0; height: 0; overflow: hidden; }`};return`${i} { ${A}
  ${u} }
${i} > :where([slot="title"]) { ${f} }
${i} > :where([slot="facts"]) { ${w} }
${i}::before, ${i}::after { ${d}
  border: 1px solid transparent; visibility: hidden; }
${i}::before { content: "${r[0]}"; }
${i}::after { content: "${r[1]}"; }
${t("[download]",["Download"],"")}
${t("[download][annotations]",["Download \u25BE"],"")}
`}var R="600px 0px",s=[{file:"tickwave.js",names:["tickwave-view","tickwave-inset","tickwave-ref"]},{file:"tickwave-chart.js",names:["tickwave-chart"]}].map(e=>({...e,selector:e.names.join(", "),state:"waiting"})),b=e=>e.names.every(t=>customElements.get(t));if(!document.querySelector("style[data-tickwave-load]")){let e=document.createElement("style");e.dataset.tickwaveLoad="",e.textContent=g()+p(),document.head.prepend(e)}var c=new IntersectionObserver(e=>{for(let t of e){if(!t.isIntersecting)continue;let n=s.find(a=>t.target.matches(a.selector));n&&U(n)}},{rootMargin:R});function U(e){if(e.state==="waiting"){if(b(e)){v(e);return}e.state="loading",import(new URL(e.file,import.meta.url).href).then(()=>v(e),t=>{e.state="waiting",console.warn(`tickwave: ${e.file} did not load:`,t)})}}function v(e){e.state="loaded";for(let t of document.querySelectorAll(e.selector))c.unobserve(t);s.every(t=>t.state==="loaded")&&(c.disconnect(),$.disconnect())}function y(e){for(let t of s)if(t.state!=="loaded"){e instanceof Element&&e.matches(t.selector)&&c.observe(e);for(let n of e.querySelectorAll(t.selector))c.observe(n)}}var $=new MutationObserver(e=>{for(let t of e)for(let n of t.addedNodes)n instanceof Element&&y(n)});for(let e of s)b(e)&&(e.state="loaded");s.some(e=>e.state!=="loaded")&&($.observe(document.documentElement,{childList:!0,subtree:!0}),y(document));
//# sourceMappingURL=tickwave-load.js.map
