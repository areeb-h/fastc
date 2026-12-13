const {execFile}=require('node:child_process');
const path=require('node:path');
const fs=require('node:fs');
module.exports=(req,res)=>{
 res.setHeader('Cache-Control','no-store');
 res.setHeader('X-Content-Type-Options','nosniff');
 // Views emit no inline script or style: everything is a same-origin asset.
 res.setHeader('Content-Security-Policy',"default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'");
 res.setHeader('Referrer-Policy','no-referrer');
 const binary=[path.join(__dirname,'../native/app'),path.join(process.cwd(),'native/app')].find(p=>fs.existsSync(p));
 if(!binary)return res.status(503).end();
 const input=JSON.stringify({method:req.method,path:new URL(req.url,'http://localhost').pathname});
 if(Buffer.byteLength(input)>=4096)return res.status(414).end();
 const child=execFile(binary,[],{timeout:2000,maxBuffer:262144,env:{PATH:'/usr/bin:/bin'}},(err,out)=>{
  if(err)return res.status(503).end();
  try{
   const r=JSON.parse(out);
   if(![200,404,405].includes(r.status)||!['text/plain','text/html; charset=utf-8'].includes(r.content_type)||typeof r.body!=='string')throw Error('invalid response');
   res.setHeader('Content-Type',r.content_type);
   if(r.status===405)res.setHeader('Allow','GET');
   res.status(r.status).end(r.body);
  }catch{return res.status(502).end();}
 });
 child.stdin.on('error',()=>{});
 child.stdin.end(input);
};
