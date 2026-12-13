const {execFile}=require('node:child_process');
const path=require('node:path');
const fs=require('node:fs');
module.exports=(req,res)=>{
 res.setHeader('Cache-Control','no-store');
 res.setHeader('X-Content-Type-Options','nosniff');
 // Views emit no inline script or style: everything is a same-origin asset.
 // The only script is the optional, compiler-generated enhancement.
 res.setHeader('Content-Security-Policy',"default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'");
 res.setHeader('Referrer-Policy','no-referrer');
 const binary=[path.join(__dirname,'../native/app'),path.join(process.cwd(),'native/app')].find(p=>fs.existsSync(p));
 if(!binary)return res.status(503).end();
 // Interactive views keep their state in the query; the native app
 // decodes and bounds it (std.html ui_request).
 const url=new URL(req.url,'http://localhost');
 const input=JSON.stringify({method:req.method,path:url.pathname,query:url.search.slice(1)});
 if(Buffer.byteLength(input)>=20480)return res.status(414).end();
 const child=execFile(binary,[],{timeout:2000,maxBuffer:262144,env:{PATH:'/usr/bin:/bin'}},(err,out)=>{
  if(err)return res.status(503).end();
  try{
   const r=JSON.parse(out);
   if(![200,303,404,405].includes(r.status)||!['text/plain','text/html; charset=utf-8'].includes(r.content_type)||typeof r.body!=='string')throw Error('invalid response');
   if(r.status===303){
    // Only same-site paths: no scheme, no authority, no controls.
    if(typeof r.location!=='string'||!/^\/(?![\/\\])[^\x00-\x20\x7f\\]*$/.test(r.location)||r.location.length>16384)throw Error('invalid redirect');
    res.setHeader('Location',r.location);
   }
   res.setHeader('Content-Type',r.content_type);
   if(r.status===405)res.setHeader('Allow','GET');
   res.status(r.status).end(r.body);
  }catch{return res.status(502).end();}
 });
 child.stdin.on('error',()=>{});
 child.stdin.end(input);
};
