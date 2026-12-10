const vscode = require('vscode');
const path = require('path');
function activate(context) {
    async function execute(action) {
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
