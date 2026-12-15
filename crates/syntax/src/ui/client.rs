//! The page enhancement script, and the entry of the browser build.
//!
//! Server views work without the script: each event is a GET form
//! submission the native server answers with the whole page. When the
//! script runs it performs the same request in the background and updates
//! the views the server rendered in place, so the page doesn't reload,
//! focus and typing are kept, and text fields update as the user types.
//! For server views no state or logic runs in the browser: the server's
//! response is the only source of truth, the address bar shows the settled
//! state without the event, and any failure falls back to the ordinary
//! navigation.
//!
//! Client views run in the browser: the script calls the WebAssembly build
//! of the same program (the native backend's C, compiled for wasm32), whose
//! generated entry renders the view the browser names. Without JavaScript
//! a client view shows its first, server-rendered state and doesn't react.
//!
//! The script is fixed and versioned; the compiler emits it only for files
//! with interactive views.

use std::fmt::Write as _;

use super::ir::{type_kind, Kind, Module, LOCAL_PARAM};

pub const RUNTIME_VERSION: &str = "fastc-ui-enhance-3";

/// A JavaScript string literal, safe inside any script context.
pub fn js_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '<' => o.push_str("\\u003c"),
            '>' => o.push_str("\\u003e"),
            '&' => o.push_str("\\u0026"),
            '\u{2028}' => o.push_str("\\u2028"),
            '\u{2029}' => o.push_str("\\u2029"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Requests run one at a time, each collecting the state form when it
/// starts, so a burst of clicks applies every event to the state the
/// previous one produced. Pending typing is coalesced into one request.
/// At most 32 events wait: while that many do, the state form's event
/// buttons are disabled, so a click is never accepted and then lost.
///
/// Client views run locally: each event instantiates the WebAssembly build
/// afresh, gives it the view's parameters, fields and event, and updates
/// the view's root from the markup it prints. Nothing changes unless the
/// run succeeds and prints exactly that view. A server rendering of the
/// page leaves client views and their local state alone; when it gives one
/// new parameters, the view renders again locally from them.
const ENHANCER: &str = r##"(()=>{"use strict";
const ID="fc-state",MAX=32,HELD="data-fc-held",Q=[],TEXT=/^(text|search|email|url|tel|password|number|date|time)$/,W=__WASM__;
let busy=false,timer=0;
const form=()=>document.getElementById(ID);
const owned=t=>t&&t.form&&t.form.id===ID&&t.name;
const roots=d=>Array.from(d.querySelectorAll("[data-fc-view]")).filter(e=>!e.parentElement.closest("[data-fc-view]"));
const CL="data-fc-client",PA="data-fc-params",later=[];
// Updates the live page to a new rendering in place, so elements keep
// their identity: a click in progress, focus and the caret survive. The
// field being edited keeps the user's newest text.
const morph=(a,b,depth,top)=>{
  if(a.nodeType!==1){if(a.nodeValue!==b.nodeValue)a.nodeValue=b.nodeValue;return}
  if(!top&&a.hasAttribute(CL)){if(a.getAttribute(PA)!==b.getAttribute(PA))later.push([a,b]);return}
  for(const x of Array.from(a.attributes))if(!b.hasAttribute(x.name))a.removeAttribute(x.name);
  for(const x of Array.from(b.attributes))if(a.getAttribute(x.name)!==x.value)a.setAttribute(x.name,x.value);
  const live=a===document.activeElement;
  if(a.tagName==="INPUT"&&!live){if(a.type==="checkbox"||a.type==="radio")a.checked=b.hasAttribute("checked");else a.value=b.getAttribute("value")||""}
  if(a.tagName==="TEXTAREA"){if(!live)a.value=b.textContent;return}
  const ac=Array.from(a.childNodes),bc=Array.from(b.childNodes);
  bc.forEach((y,i)=>{const x=ac[i];
    if(x&&depth<512&&x.nodeType===y.nodeType&&x.nodeName===y.nodeName&&(x.nodeType!==1||(x.id===y.id&&x.getAttribute(CL)===y.getAttribute(CL))))morph(x,y,depth+1,false);
    else if(x)x.replaceWith(document.adoptNode(y));
    else a.appendChild(document.adoptNode(y))});
  for(let i=bc.length;i<ac.length;i++)ac[i].remove()};
const swap=doc=>{
  if(!doc.body||!doc.getElementById(ID))return false;
  morph(document.body,doc.body,0,false);
  if(doc.title)document.title=doc.title;
  for(const [a,b] of later.splice(0)){a.setAttribute(PA,b.getAttribute(PA)||"");local(a,null,b)}
  return !!form()};
const query=f=>{const p=new URLSearchParams();for(const [k,v] of new FormData(f))if(typeof v==="string")p.append(k,v);return p};
const at=p=>{const q=p.toString();return location.pathname+(q?"?"+q:"")};
const settled=()=>{const f=form();return f?at(query(f)):location.pathname+location.search};
// Disables the state form's enabled event buttons while the queue is
// full, and enables again only those it disabled.
const hold=()=>{const f=form();if(!f)return;const full=Q.length>=MAX;
  for(const b of document.querySelectorAll("button[name]")){if(b.form!==f)continue;
    if(full&&!b.disabled){b.disabled=true;b.setAttribute(HELD,"")}
    else if(!full&&b.hasAttribute(HELD)){b.disabled=false;b.removeAttribute(HELD)}}};
const run=async job=>{
  const f=form();if(!f)return false;
  const p=query(f);
  if(job.ev)p.append(job.ev[0],job.ev[1]);
  const u=at(p);
  for(const e of roots(document))e.setAttribute("aria-busy","true");
  try{
    const r=await fetch(u,{headers:{Accept:"text/html"},credentials:"same-origin"});
    if(!r.ok||new URL(r.url).origin!==location.origin||!(r.headers.get("content-type")||"").startsWith("text/html"))throw 0;
    if(!swap(new DOMParser().parseFromString(await r.text(),"text/html")))throw 0;
    history.replaceState(history.state,"",settled());
    hold();
  }catch(_){Q.length=0;location.assign(u+job.hash);return false}
  finally{for(const e of roots(document))e.removeAttribute("aria-busy")}
  return true};
const pump=async()=>{if(busy)return;busy=true;try{while(Q.length){const job=Q.shift();hold();if(!await run(job))break}}finally{busy=false}};
const push=job=>{const last=Q[Q.length-1];if(!job.ev&&last&&!last.ev)return;
  if(Q.length>=MAX){if(job.ev)console.warn("fastc: "+MAX+" events are waiting; this one was not sent");return}
  Q.push(job);hold();pump()};
const hash=t=>{const v=t&&t.closest&&t.closest("[data-fc-view]");return v?"#"+v.id:""};
document.addEventListener("submit",e=>{
  if(!(e.target instanceof HTMLFormElement)||e.target.id!==ID)return;
  e.preventDefault();clearTimeout(timer);
  const s=e.submitter;push({ev:s&&s.name?[s.name,s.value]:null,hash:hash(s||document.activeElement)})});
document.addEventListener("input",e=>{
  const t=e.target;if(e.isComposing||!owned(t)||!(t.tagName==="TEXTAREA"||TEXT.test(t.type)))return;
  clearTimeout(timer);timer=setTimeout(()=>push({ev:null,hash:hash(t)}),250)});
document.addEventListener("change",e=>{
  const t=e.target;if(!owned(t)||t.tagName==="TEXTAREA"||TEXT.test(t.type))return;
  push({ev:null,hash:hash(t)})});
// Client views.
const enc=new TextEncoder(),dec=new TextDecoder("utf-8",{fatal:true}),typing=new Set();
let mod=null,loading=null,chain=Promise.resolve();
const load=()=>loading||(loading=(async()=>{
  if(!W)throw new Error("fastc: no WebAssembly build for client views");
  const r=await fetch(W,{credentials:"same-origin"});
  if(!r.ok||new URL(r.url).origin!==location.origin)throw new Error("fastc: can't load "+W);
  mod=await WebAssembly.compile(await r.arrayBuffer())})());
const fields=root=>{
  const p=new URLSearchParams(root.getAttribute(PA)||"");
  for(const f of root.querySelectorAll("[data-fc-field]"))if(f.closest("["+CL+"]")===root)p.append(f.getAttribute("data-fc-field"),f.type==="checkbox"?(f.checked?"true":"false"):f.value);
  return p};
const render=(root,ev)=>{
  const name=root.getAttribute(CL),p=fields(root);
  if(ev)p.append("fc-event",ev);
  const input=enc.encode(name+"\n"+p.toString());
  const x=new WebAssembly.Instance(mod,{}).exports;
  const to=x.fc_wasm_input(input.length);
  if(!to)throw new Error("fastc: the state of client view "+name+" is too large");
  new Uint8Array(x.memory.buffer,to,input.length).set(input);
  let code;try{code=x.fc_wasm_run()}catch(_){code=x.fc_wasm_status()}
  const bytes=(p,n)=>new Uint8Array(x.memory.buffer,p,n);
  if(code!==0){const n=Math.min(x.fc_wasm_err_len()>>>0,4096);throw new Error("fastc: client view "+name+" failed"+(n?": "+new TextDecoder().decode(bytes(x.fc_wasm_err_ptr(),n)):""))}
  const n=x.fc_wasm_out_len()>>>0;
  if(n===4294967295)throw new Error("fastc: client view "+name+" rendered too much");
  const doc=new DOMParser().parseFromString(dec.decode(bytes(x.fc_wasm_out_ptr(),n)),"text/html"),b=doc.body.firstElementChild;
  if(!b||doc.body.childElementCount!==1||b.getAttribute(CL)!==name)throw new Error("fastc: client view "+name+" rendered unexpected markup");
  return b};
const local=(root,ev,fallback)=>{chain=chain.then(async()=>{
  typing.delete(root);
  if(!root.isConnected)return;
  try{await load();morph(root,render(root,ev),0,true)}
  catch(e){console.error(e);if(fallback&&root.isConnected)morph(root,fallback,0,true)}})};
document.addEventListener("click",e=>{
  const t=e.target instanceof Element&&e.target.closest("button[data-fc-event]");
  const root=t&&!t.disabled&&t.closest("["+CL+"]");
  if(root)local(root,t.getAttribute("data-fc-event"),null)});
document.addEventListener("input",e=>{
  const t=e.target;if(e.isComposing||!(t instanceof Element)||!t.hasAttribute("data-fc-field"))return;
  const root=t.closest("["+CL+"]");
  if(root&&!typing.has(root)){typing.add(root);local(root,null,null)}});
if(W&&document.querySelector("["+CL+"]"))load().catch(e=>console.error(e));
})();
"##;

/// The entry of a file's browser build (ADR 0076): a `main` that reads a
/// client view's name and local request from standard input, renders the
/// view from them and prints its markup. None when no view is a client
/// view. Parameters come back exactly as the view's root wrote them.
pub fn wasm_entry(m: &Module) -> Option<String> {
    let views: Vec<_> = m.views.iter().filter(|v| v.client()).collect();
    if views.is_empty() {
        return None;
    }
    let mut out = String::from("fn main() {\n    ui__input = html.ui_client_input()\n    ui__view = html.ui_client_view(ui__input)\n    ui__r = html.ui_request(html.ui_client_query(ui__input))\n");
    for (i, v) in views.iter().enumerate() {
        let mut args: Vec<String> = v.params.iter().map(|p| {
            let decode = match type_kind(&p.ty) {
                Kind::Int => "ui_param_int",
                Kind::Bool => "ui_param_bool",
                _ => "ui_param_str",
            };
            format!("{}: html.{decode}(ui__r, {})", p.name, js_str(&p.name))
        }).collect();
        args.push(format!("{LOCAL_PARAM}: ui__r"));
        let lead = if i == 0 { "    if" } else { " else if" };
        let _ = write!(out, "{lead} ui__view == {} {{\n        print(html.render_view({}({})))\n    }}", js_str(&v.name), v.name, args.join(", "));
    }
    out.push_str(" else {\n        panic(\"the browser named no client view of this file\")\n    }\n}\n");
    Some(out)
}

/// The enhancement script, when the file has interactive views. `wasm` is
/// the local URL of the file's WebAssembly build, which client views need.
pub fn javascript(m: &Module, wasm: Option<&str>) -> Option<String> {
    if !m.views.iter().any(|v| v.interactive()) {
        return None;
    }
    let url = wasm.map_or("null".to_string(), js_str);
    let mut out = String::new();
    let _ = write!(out, "/* {RUNTIME_VERSION}: generated by the Fastc compiler; do not edit. */\n{}", ENHANCER.replacen("__WASM__", &url, 1));
    Some(out)
}
