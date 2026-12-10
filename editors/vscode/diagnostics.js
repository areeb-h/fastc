const path = require('path');
const {compilerFor} = require('./compiler');
const {execFile} = require('child_process');

function column(text, col) {
    return Array.from(text).slice(0, Math.max(0, col - 1)).join('').length;
}

function register(context, vscode) {
    const collection = vscode.languages.createDiagnosticCollection('fastc');
    const pending = new Map();
    const timers = new Map();
    const output = vscode.window.createOutputChannel('Fastc Diagnostics');
    context.subscriptions.push(collection, output);
    function cancel(doc) {
        if (doc.languageId !== 'fastc' || doc.uri.scheme !== 'file') return;
        const key = doc.uri.toString();
        clearTimeout(timers.get(key));
        timers.delete(key);
        const job = pending.get(key);
        pending.delete(key);
        if (job) job.kill();
        collection.delete(doc.uri);
    }
    function check(doc) {
        if (doc.languageId !== 'fastc' || doc.uri.scheme !== 'file') return;
        cancel(doc);
        const config = vscode.workspace.getConfiguration('fastc', doc.uri);
        if (!vscode.workspace.isTrusted || !(doc.isDirty ? config.get('liveDiagnostics', false) : config.get('checkOnSave', true))) return;
        const file = doc.uri.fsPath;
        const version = doc.version;
        const key = doc.uri.toString();
        const compiler = compilerFor(vscode, doc.uri);
        const dirty = doc.isDirty;
        const source = dirty ? doc.getText() : null;
        if (source !== null && Buffer.byteLength(source, 'utf8') > 8 * 1024 * 1024) return;
        const job = execFile(compiler, dirty ? ['check-buffer', file] : ['check', file, '--json-v1'],
            {cwd:path.dirname(file), timeout:10000, maxBuffer:2*1024*1024, windowsHide:true},
            (error, stdout) => {
                if (pending.get(key) !== job) return;
                pending.delete(key);
                if (doc.isClosed || doc.version !== version) return;
                try {
                    const result = JSON.parse(stdout);
                    if (error && (error.killed || typeof error.code !== 'number')) throw error;
                    if (result.schema_version !== 1 || !['ok','source_error'].includes(result.status) || !Array.isArray(result.diagnostics)) throw new Error('Unsupported diagnostic response');
                    const items = [];
                    for (const item of result.diagnostics) {
                        if (!item || typeof item !== 'object') continue;
                        if (typeof item.file !== 'string' || path.resolve(path.dirname(file), item.file) !== file) continue;
                        if (![item.line,item.col,item.end_line,item.end_col].every(n => Number.isSafeInteger(n) && n >= 1) || typeof item.message !== 'string') continue;
                        const startLine = Math.min(doc.lineCount-1,item.line-1);
                        const endLine = Math.min(doc.lineCount-1,item.end_line-1);
                        const start = new vscode.Position(startLine,column(doc.lineAt(startLine).text,item.col));
                        const end = new vscode.Position(endLine,column(doc.lineAt(endLine).text,item.end_col));
                        const range = new vscode.Range(start,end.isBefore(start)?start:end);
                        const diag = new vscode.Diagnostic(range,item.message+(typeof item.help === 'string' && item.help ? '\nHelp: '+item.help : ''),vscode.DiagnosticSeverity.Error);
                        diag.source = 'Fastc';
                        items.push(diag);
                    }
                    collection.set(doc.uri,items);
                } catch (e) {
                    output.appendLine(compiler+' | '+file+': '+(error ? error.message : e.message));
                }
            });
        pending.set(key,job);
        if (dirty && job.stdin) {
            job.stdin.on('error', () => {});
            job.stdin.end(source, 'utf8');
        }
    }
    context.subscriptions.push(vscode.workspace.onDidSaveTextDocument(check),
        vscode.workspace.onDidOpenTextDocument(check),
        vscode.workspace.onDidChangeTextDocument(e => { if (!e.contentChanges.length || e.document.languageId !== 'fastc' || e.document.uri.scheme !== 'file') return;
            const doc = e.document;
            cancel(doc);
            if (vscode.workspace.isTrusted && vscode.workspace.getConfiguration('fastc', doc.uri).get('liveDiagnostics', false)) {
                const key = doc.uri.toString();
                timers.set(key, setTimeout(() => { timers.delete(key); check(doc); }, 350));
            } }),
        vscode.workspace.onDidCloseTextDocument(cancel),
        vscode.workspace.onDidChangeConfiguration(e => { if (e.affectsConfiguration('fastc')) for (const doc of vscode.workspace.textDocuments) check(doc); }),
        {dispose(){for(const timer of timers.values()) clearTimeout(timer);timers.clear();for(const job of pending.values()) job.kill();pending.clear();}});
    for(const doc of vscode.workspace.textDocuments) check(doc);
}
module.exports = {register,column};
