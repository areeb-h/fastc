const {execFile}=require('node:child_process');
const path=require('node:path');
const fs=require('node:fs');
module.exports=(req,res)=>{
 res.setHeader('Cache-Control','no-store');
 res.setHeader('X-Content-Type-Options','nosniff');
 const binary=[path.join(__dirname,'../native/app'),path.join(process.cwd(),'native/app')].find(p=>fs.existsSync(p));
 if(!binary)return res.status(503).end();
 const input=JSON.stringify({method:req.method,path:new URL(req.url,'http://localhost').pathname});
 if(Buffer.byteLength(input)>=4096)return res.status(414).end();
 const child=execFile(binary,[],{timeout:2000,maxBuffer:16384,env:{PATH:'/usr/bin:/bin'}},(err,out)=>{
  if(err)return res.status(503).end();
  try{
   const r=JSON.parse(out);
   if(![200,404,405].includes(r.status)||!['text/plain','text/html; charset=utf-8'].includes(r.content_type)||typeof r.body!=='string')throw Error('invalid response');
   res.setHeader('Content-Type',r.content_type);
   if(r.status===405)res.setHeader('Allow','GET');
   const body=r.status===200&&r.content_type==='text/html; charset=utf-8'?r.body.replace('</body>',()=>"<script>\n(()=>{\"use strict\";\nconst panel=document.querySelector(\".panel\");if(!panel)return;\nconst accounts=Array.from(panel.querySelectorAll(\".metric\"));\nconst controls=document.createElement(\"div\");\nconst search=document.createElement(\"input\");search.type=\"search\";search.placeholder=\"Search accounts\";search.setAttribute(\"aria-label\",\"Search accounts\");\nconst status=document.createElement(\"p\");status.setAttribute(\"aria-live\",\"polite\");\nconst details=document.createElement(\"p\");details.setAttribute(\"aria-live\",\"polite\");\nconst reset=document.createElement(\"button\");reset.type=\"button\";reset.textContent=\"Reset\";\ncontrols.append(search,reset,status,details);panel.insertBefore(controls,accounts[0]||null);\nfunction filter(){const q=search.value.trim().toLowerCase();let n=0;for(const a of accounts){const match=a.textContent.toLowerCase().includes(q);a.hidden=!match;if(match)n++;}status.textContent=n+\" of \"+accounts.length+\" accounts\";details.textContent=\"\";}\nfor(const a of accounts){const label=a.querySelector(\"p\")?.textContent||\"Account\";const balance=a.querySelector(\"h2\")?.textContent||\"\";const b=document.createElement(\"button\");b.type=\"button\";b.textContent=\"View account\";b.setAttribute(\"aria-label\",\"View \"+label);b.addEventListener(\"click\",()=>{details.textContent=label+\" — \"+balance;});a.append(b);}\nsearch.addEventListener(\"input\",filter);reset.addEventListener(\"click\",()=>{search.value=\"\";filter();search.focus();});filter();\n})();\n</script>"+'</body>'):r.body;
   res.status(r.status).end(body);
  }catch{return res.status(502).end();}
 });
 child.stdin.on('error',()=>{});
 child.stdin.end(input);
};
