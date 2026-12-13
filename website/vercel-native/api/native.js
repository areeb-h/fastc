const {execFile}=require('node:child_process'); const path=require('node:path');
module.exports=(req,res)=>{
 if(req.method!=='GET'){res.setHeader('Allow','GET');return res.status(405).end();}
 execFile(path.join(process.cwd(),'native','probe'),[],{timeout:2000,maxBuffer:4096,env:{PATH:'/usr/bin:/bin'}},(err,stdout)=>{
 if(err||stdout.trim()!=='Fastc native execution')return res.status(503).json({ok:false,error:'Native execution unavailable'});
 res.setHeader('Cache-Control','no-store');res.status(200).json({ok:true,output:stdout.trim()});
 });
};
