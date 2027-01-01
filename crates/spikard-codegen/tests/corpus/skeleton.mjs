// Print the kinds of the declarations of each TypeScript file named on the command line, without their names.

import { readFileSync } from "node:fs";
import { createRequire } from "node:module";

const ts = createRequire(import.meta.url)(process.env.SPIKARD_TYPESCRIPT);
const { SyntaxKind } = ts;

const DECLARATIONS = new Set([
  SyntaxKind.ClassDeclaration,
  SyntaxKind.ClassExpression,
  SyntaxKind.ClassStaticBlockDeclaration,
  SyntaxKind.Constructor,
  SyntaxKind.EnumDeclaration,
  SyntaxKind.EnumMember,
  SyntaxKind.FunctionDeclaration,
  SyntaxKind.GetAccessor,
  SyntaxKind.ImportDeclaration,
  SyntaxKind.InterfaceDeclaration,
  SyntaxKind.MethodDeclaration,
  SyntaxKind.MethodSignature,
  SyntaxKind.ModuleDeclaration,
  SyntaxKind.PropertyDeclaration,
  SyntaxKind.PropertySignature,
  SyntaxKind.SetAccessor,
  SyntaxKind.TypeAliasDeclaration,
  SyntaxKind.VariableDeclaration,
]);

function skeleton(path) {
  const source = ts.createSourceFile(path, readFileSync(path, "utf8"), ts.ScriptTarget.ES2022, true);
  if (source.parseDiagnostics.length > 0) {
    throw new Error(`${path}: ${ts.formatDiagnostics(source.parseDiagnostics, ts.createCompilerHost({}))}`);
  }
  const found = source.statements.map((statement) => `statement ${SyntaxKind[statement.kind]}`);
  const visit = (node) => {
    if (DECLARATIONS.has(node.kind)) {
      found.push(SyntaxKind[node.kind]);
    }
    ts.forEachChild(node, visit);
  };
  visit(source);
  return found.sort();
}

process.stdout.write(JSON.stringify(process.argv.slice(2).map((path) => skeleton(path))));
