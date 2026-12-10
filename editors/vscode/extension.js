const vscode = require('vscode');
const {compilerFor} = require('./compiler');
const path = require('path');
const fs = require('fs/promises');
const os = require('os');
const {execFile} = require('child_process');
const {promisify} = require('util');
const exec = promisify(execFile);
function activate(context) {
    require('./diagnostics').register(context, vscode);
    const status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 50);
    status.command = 'fastc.showCompiler';
    function refresh() {
        const doc = vscode.window.activeTextEditor?.document;
        if (!doc || doc.languageId !== 'fastc' || !vscode.workspace.isTrusted) { status.hide(); return; }
        status.text = '$(terminal) Fastc';
        status.tooltip = 'Compiler: ' + compilerFor(vscode, doc.uri);
        status.show();
    }
    context.subscriptions.push(status, vscode.window.onDidChangeActiveTextEditor(refresh),
        vscode.workspace.onDidChangeConfiguration(refresh),
        vscode.commands.registerCommand('fastc.showCompiler', () => {
            const doc = vscode.window.activeTextEditor?.document;
            if (doc?.languageId === 'fastc' && vscode.workspace.isTrusted)
                vscode.window.showInformationMessage('Fastc compiler: ' + compilerFor(vscode, doc.uri));
        }));
    refresh();
    context.subscriptions.push(vscode.languages.registerDocumentFormattingEditProvider('fastc', {
        async provideDocumentFormattingEdits(document, options, token) {
            if (!vscode.workspace.isTrusted || token.isCancellationRequested) return [];
            const original = document.getText();
            const version = document.version;
            const compiler = compilerFor(vscode, document.uri);
            let dir;
            const controller = new AbortController();
            const cancellation = token.onCancellationRequested(() => controller.abort());
            try {
                if (token.isCancellationRequested) return [];
                dir = await fs.mkdtemp(path.join(os.tmpdir(), 'fastc-format-'));
                const file = path.join(dir, 'format.fc');
                await fs.writeFile(file, original, 'utf8');
                await exec(compiler, ['fmt', file], {timeout: 10000, maxBuffer: 1024 * 1024, windowsHide: true, signal: controller.signal});
                let formatted = await fs.readFile(file, 'utf8');
                if (document.eol === vscode.EndOfLine.CRLF) formatted = formatted.replace(/\r?\n/g, '\r\n');
                if (token.isCancellationRequested || document.version !== version || formatted === original) return [];
                return [vscode.TextEdit.replace(new vscode.Range(document.positionAt(0), document.positionAt(original.length)), formatted)];
            } catch (error) {
                if (!token.isCancellationRequested) vscode.window.showWarningMessage('Fastc formatting failed: ' + error.message);
                return [];
            } finally {
                cancellation.dispose();
                if (dir) await fs.rm(dir, {recursive:true, force:true}).catch(() => {});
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
        const compiler = compilerFor(vscode, editor.document.uri);
        const task = new vscode.Task({type:'fastc', action}, vscode.workspace.getWorkspaceFolder(editor.document.uri) || vscode.TaskScope.Workspace,
            action + ' ' + path.basename(file), 'Fastc',
            new vscode.ProcessExecution(compiler, [action, file], {cwd:path.dirname(file)}));
        try {
            await vscode.tasks.executeTask(task);
        } catch (error) {
            vscode.window.showErrorMessage('Fastc task failed: ' + error.message);
        }
    }
    for (const action of ['run','check']) {
        context.subscriptions.push(vscode.commands.registerCommand('fastc.' + action, () => execute(action)));
    }
}
module.exports = {activate};
