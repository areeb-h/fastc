const vscode = require('vscode');
const path = require('path');
const fs = require('fs/promises');
const os = require('os');
const {execFile} = require('child_process');
const {promisify} = require('util');
const exec = promisify(execFile);
function activate(context) {
    require('./diagnostics').register(context, vscode);
    context.subscriptions.push(vscode.languages.registerDocumentFormattingEditProvider('fastc', {
        async provideDocumentFormattingEdits(document, options, token) {
            if (!vscode.workspace.isTrusted || token.isCancellationRequested) return [];
            const original = document.getText();
            const version = document.version;
            const compiler = vscode.workspace.getConfiguration('fastc', document.uri).get('compilerPath', 'fastc');
            const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'fastc-format-'));
            try {
                const file = path.join(dir, 'format.fc');
                await fs.writeFile(file, original, 'utf8');
                await exec(compiler, ['fmt', file], {timeout: 10000, maxBuffer: 1024 * 1024, windowsHide: true});
                let formatted = await fs.readFile(file, 'utf8');
                if (document.eol === vscode.EndOfLine.CRLF) formatted = formatted.replace(/\r?\n/g, '\r\n');
                if (token.isCancellationRequested || document.version !== version || formatted === original) return [];
                return [vscode.TextEdit.replace(new vscode.Range(document.positionAt(0), document.positionAt(original.length)), formatted)];
            } catch (error) {
                if (!token.isCancellationRequested) vscode.window.showWarningMessage('Fastc formatting failed: ' + error.message);
                return [];
            } finally {
                await fs.rm(dir, {recursive:true, force:true});
            }
        }
    }));
    async function execute(action) {
        if (!vscode.workspace.isTrusted) return;
        const editor = vscode.window.activeTextEditor;
        if (!editor || editor.document.languageId !== 'fastc' || editor.document.uri.scheme !== 'file') {
            vscode.window.showWarningMessage('Open a saved Fastc source file first.');
            return;
        }
        if (editor.document.isDirty && !(await editor.document.save())) return;
        const file = editor.document.uri.fsPath;
        const compiler = vscode.workspace.getConfiguration('fastc', editor.document.uri).get('compilerPath', 'fastc');
        const task = new vscode.Task({type:'fastc', action}, vscode.workspace.getWorkspaceFolder(editor.document.uri) || vscode.TaskScope.Workspace,
            action + ' ' + path.basename(file), 'Fastc',
            new vscode.ProcessExecution(compiler, [action, file], {cwd:path.dirname(file)}));
        await vscode.tasks.executeTask(task);
    }
    for (const action of ['run','check']) {
        context.subscriptions.push(vscode.commands.registerCommand('fastc.' + action, () => execute(action)));
    }
}
module.exports = {activate};
