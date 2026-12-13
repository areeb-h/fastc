//! The page enhancement script. Interactive views work without it: each
//! event is a GET form submission the native server answers with the whole
//! page. When the script runs it performs the same request in the
//! background and swaps in the views the server rendered, so the page
//! doesn't reload, focus and typing are kept, and text fields update as
//! the user types. No state or logic runs in the browser: the server's
//! response is the only source of truth, the address bar shows the settled
//! state without the event, and any failure falls back to the ordinary
//! navigation.
//!
//! The script is fixed and versioned; the compiler emits it only for files
//! with interactive views.

use std::fmt::Write as _;

use super::ir::Module;

pub const RUNTIME_VERSION: &str = "fastc-ui-enhance-1";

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
const ENHANCER: &str = r##"(()=>{"use strict";
const ID="fc-state",Q=[],TEXT=/^(text|search|email|url|tel|password|number|date|time)$/;
let busy=false,timer=0;
const form=()=>document.getElementById(ID);
const owned=t=>t&&t.form&&t.form.id===ID&&t.name;
const roots=d=>Array.from(d.querySelectorAll("[data-fc-view]")).filter(e=>!e.parentElement.closest("[data-fc-view]"));
// Updates the live page to the server's rendering in place, so elements
// keep their identity: a click in progress, focus and the caret survive.
// The field being edited keeps the user's newest text.
const morph=(a,b,depth)=>{
  if(a.nodeType!==1){if(a.nodeValue!==b.nodeValue)a.nodeValue=b.nodeValue;return}
  for(const x of Array.from(a.attributes))if(!b.hasAttribute(x.name))a.removeAttribute(x.name);
  for(const x of Array.from(b.attributes))if(a.getAttribute(x.name)!==x.value)a.setAttribute(x.name,x.value);
  const live=a===document.activeElement;
  if(a.tagName==="INPUT"&&!live){if(a.type==="checkbox"||a.type==="radio")a.checked=b.hasAttribute("checked");else a.value=b.getAttribute("value")||""}
  if(a.tagName==="TEXTAREA"){if(!live)a.value=b.textContent;return}
  const ac=Array.from(a.childNodes),bc=Array.from(b.childNodes);
  bc.forEach((y,i)=>{const x=ac[i];
    if(x&&depth<512&&x.nodeType===y.nodeType&&x.nodeName===y.nodeName&&(x.nodeType!==1||x.id===y.id))morph(x,y,depth+1);
    else if(x)x.replaceWith(document.adoptNode(y));
    else a.appendChild(document.adoptNode(y))});
  for(let i=bc.length;i<ac.length;i++)ac[i].remove()};
const swap=doc=>{
  if(!doc.body||!doc.getElementById(ID))return false;
  morph(document.body,doc.body,0);
  if(doc.title)document.title=doc.title;
  return !!form()};
const query=f=>{const p=new URLSearchParams();for(const [k,v] of new FormData(f))if(typeof v==="string")p.append(k,v);return p};
const at=p=>{const q=p.toString();return location.pathname+(q?"?"+q:"")};
const settled=()=>{const f=form();return f?at(query(f)):location.pathname+location.search};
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
  }catch(_){Q.length=0;location.assign(u+job.hash);return false}
  finally{for(const e of roots(document))e.removeAttribute("aria-busy")}
  return true};
const pump=async()=>{if(busy)return;busy=true;try{while(Q.length)if(!await run(Q.shift()))break}finally{busy=false}};
const push=job=>{const last=Q[Q.length-1];if(!job.ev&&last&&!last.ev)return;if(Q.length<32){Q.push(job);pump()}};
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
})();
"##;

/// The enhancement script, when the file has interactive views.
pub fn javascript(m: &Module) -> Option<String> {
    if !m.views.iter().any(|v| v.interactive()) {
        return None;
    }
    let mut out = String::new();
    let _ = write!(out, "/* {RUNTIME_VERSION}: generated by the Fastc compiler; do not edit. */\n{ENHANCER}");
    Some(out)
}
