// Print what each TypeScript file named on the command line declares, as TypeScript's own parser sees it.

import { readFileSync } from "node:fs";
import { createRequire } from "node:module";

/**
 * The compiler, loaded from the path in SPIKARD_TYPESCRIPT. TypeScript 7 has no parser API for JavaScript, so this is
 * an earlier version.
 */
const ts = createRequire(import.meta.url)(process.env.SPIKARD_TYPESCRIPT);
const { SyntaxKind } = ts;

function report(path) {
  const source = ts.createSourceFile(path, readFileSync(path, "utf8"), ts.ScriptTarget.ES2022, true);
  if (source.parseDiagnostics.length > 0) {
    throw new Error(`${path}: ${ts.formatDiagnostics(source.parseDiagnostics, ts.createCompilerHost({}))}`);
  }
  const declarations = [];
  const strings = [];
  const unexpected = (node) => declarations.push(`unexpected ${node ? SyntaxKind[node.kind] : "nothing"}`);
  const string = (node) => (node?.kind === SyntaxKind.StringLiteral ? strings.push(node.text) : unexpected(node));

  const property = (type, member) => {
    if (!ts.isPropertyDeclaration(member) || member.type?.typeArguments?.length !== 1) {
      return unexpected(member);
    }
    declarations.push(`member ${type}.${member.name.text}`);
    string(member.type.typeArguments[0].literal);
    if (member.initializer) {
      string(member.initializer);
    }
  };
  const statement = (node) => {
    if (ts.isClassDeclaration(node)) {
      declarations.push(`type ${node.name.text}`);
      node.members.forEach((member) => {
        property(node.name.text, member);
      });
    } else if (ts.isEnumDeclaration(node)) {
      declarations.push(`type ${node.name.text}`);
      for (const member of node.members) {
        declarations.push(`member ${node.name.text}.${member.name.text}`);
        string(member.initializer);
      }
    } else if (ts.isFunctionDeclaration(node)) {
      declarations.push(
        `function ${node.name.text}(${node.parameters.map((parameter) => parameter.name.text).join(", ")})`,
      );
      for (const child of node.body.statements) {
        if (ts.isReturnStatement(child) && ts.isArrayLiteralExpression(child.expression)) {
          child.expression.elements.forEach(string);
        } else {
          unexpected(child);
        }
      }
    } else {
      unexpected(node);
    }
  };
  source.statements.forEach(statement);
  const directives = [...(source.commentDirectives ?? []), ...(source.checkJsDirective ? ["checkJs"] : [])];
  declarations.push(...directives.map(() => "unexpected compiler directive"));
  return { declarations, strings };
}

process.stdout.write(JSON.stringify(process.argv.slice(2).map((path) => report(path))));
