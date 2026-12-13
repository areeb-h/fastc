const {execFile}=require('node:child_process');
const path=require('node:path');
const fs=require('node:fs');
module.exports=(req,res)=>{
 res.setHeader('Cache-Control','no-store');
 if(req.method!=='GET'){res.setHeader('Allow','GET');return res.status(405).end();}
 const candidates=[path.join(__dirname,'../native/probe'),path.join(process.cwd(),'native/probe')];
 const binary=candidates.find(p=>fs.existsSync(p));
 if(!binary)return res.status(503).json({ok:false,stage:'bundle',error:'Native executable missing'});
 execFile(binary,[],{timeout:2000,maxBuffer:4096,env:{PATH:'/usr/bin:/bin'}},(err,stdout)=>{
 if(err){console.error('native execution',err.code,err.signal);return res.status(503).json({ok:false,stage:'exec',code:typeof err.code==='string'?err.code:'exit',signal:err.signal||null});}
 if(stdout.trim()!=='Fastc native execution')return res.status(503).json({ok:false,stage:'output'});
 res.status(200).json({ok:true,output:stdout.trim()});
 });
};
