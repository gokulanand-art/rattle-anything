//! TypeScript and JavaScript, read with the oxc parser. A JavaScript file takes its types from the
//! declaration file beside it.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Result, bail};
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    ArrowFunctionBody, ArrowFunctionExpression, BindingPattern, CallExpression, Declaration,
    ExportDefaultDeclarationKind, Expression, FormalParameters, Function, FunctionBody,
    IdentifierReference, NumericLiteral, Statement, StringLiteral, TSType, TSTypeAnnotation,
    TSTypeName, TSTypeOperatorOperator, UnaryExpression, VariableDeclaration,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};

use super::{Constants, Found, Param, Signature};
use crate::types::Type;

pub(super) fn read(path: &Path, text: &str) -> Result<Vec<Found>> {
    let mut found = exports(path, text)?;
    let Some(declarations) = declaration_file(path) else {
        return Ok(found);
    };
    crate::job::allowed(&declarations)?;
    let text = std::fs::read_to_string(&declarations)?;
    let declared = exports(&declarations, &text)?;
    for f in &mut found {
        // A declaration that comes twice is an overload, and no single signature.
        let same: Vec<_> = declared.iter().filter(|d| d.name == f.name).collect();
        f.signature = match same[..] {
            [one] => one.signature.clone(),
            [] => Err(format!("{} does not declare it", declarations.display())),
            _ => Err("it is overloaded".into()),
        };
    }
    Ok(found)
}

fn declaration_file(path: &Path) -> Option<std::path::PathBuf> {
    let to = match path.extension()?.to_str()? {
        "js" => "d.ts",
        "mjs" => "d.mts",
        _ => return None,
    };
    Some(path.with_extension(to)).filter(|p| p.is_file())
}

fn exports(path: &Path, text: &str) -> Result<Vec<Found>> {
    let allocator = Allocator::default();
    let kind = SourceType::from_path(path).unwrap_or_else(|_| SourceType::ts());
    let parsed = Parser::new(&allocator, text, kind).parse();
    if parsed.fatal_error || !parsed.diagnostics.is_empty() {
        let first = parsed.diagnostics.iter().next();
        bail!(
            "{}",
            first.map_or("it does not parse".into(), ToString::to_string)
        );
    }
    let lines = Lines(text);
    let mut out: Vec<Found> = Vec::new();
    // Functions of the module by name, for `export { f as g }` below or above them.
    let mut local: BTreeMap<String, Found> = BTreeMap::new();
    let mut names: Vec<(String, String)> = Vec::new();
    let mut keep = |name: &str, found: Found| {
        if let Some(old) = local.get_mut(name) {
            old.signature = Err("it is overloaded".into());
        } else {
            local.insert(name.to_string(), found);
        }
    };
    for statement in &parsed.program.body {
        match statement {
            Statement::FunctionDeclaration(f) => {
                if let Some(id) = &f.id {
                    keep(id.name.as_str(), lines.function(id.name.as_str(), f));
                }
            }
            Statement::VariableDeclaration(v) => {
                for (name, found) in lines.variables(v) {
                    keep(&name, found);
                }
            }
            Statement::ExportDeclaration(e) => match &e.declaration {
                Declaration::FunctionDeclaration(f) => {
                    if let Some(id) = &f.id {
                        let name = id.name.as_str();
                        keep(name, lines.function(name, f));
                        names.push((name.into(), name.into()));
                    }
                }
                Declaration::VariableDeclaration(v) => {
                    for (name, found) in lines.variables(v) {
                        names.push((name.clone(), name.clone()));
                        keep(&name, found);
                    }
                }
                _ => {}
            },
            Statement::ExportNamedDeclaration(e) if !e.export_kind.is_type() => {
                for s in &e.specifiers {
                    names.push((s.local.name().to_string(), s.exported.name().to_string()));
                }
            }
            Statement::ExportDefaultDeclaration(e) => match &e.declaration {
                ExportDefaultDeclarationKind::FunctionDeclaration(f) => {
                    let name = f.id.as_ref().map_or("default", |id| id.name.as_str());
                    keep(name, lines.function(name, f));
                    names.push((name.into(), "default".into()));
                }
                ExportDefaultDeclarationKind::ArrowFunctionExpression(f) => {
                    out.push(lines.arrow("default", f));
                }
                ExportDefaultDeclarationKind::Identifier(id) => {
                    names.push((id.name.to_string(), "default".into()));
                }
                _ => {}
            },
            _ => {}
        }
    }
    let mut seen_names = std::collections::BTreeSet::new();
    names.retain(|pair| seen_names.insert(pair.clone()));
    for (inner, outer) in names {
        if let Some(found) = local.get(&inner) {
            out.push(Found {
                name: outer,
                line: found.line,
                lines: found.lines,
                signature: found.signature.clone(),
                effects: found.effects.clone(),
                loops: found.loops,
                constants: found.constants.clone(),
            });
        }
    }
    out.sort_by_key(|f| f.line);
    Ok(out)
}

struct Lines<'t>(&'t str);

impl Lines<'_> {
    fn line(&self, at: u32) -> u32 {
        let before = &self.0.as_bytes()[..at as usize];
        before.iter().filter(|b| **b == b'\n').count() as u32 + 1
    }

    fn found(
        &self,
        name: &str,
        span: Span,
        signature: Result<Signature, String>,
        body: Body,
    ) -> Found {
        let line = self.line(span.start);
        Found {
            name: name.to_string(),
            line,
            lines: self.line(span.end) - line + 1,
            signature,
            effects: body.effects,
            loops: body.loops,
            constants: body.constants,
        }
    }

    fn function(&self, name: &str, f: &Function) -> Found {
        let refused = if f.r#async {
            Some("it is async")
        } else if f.generator {
            Some("it is a generator")
        } else if f.type_parameters.is_some() {
            Some("it is generic")
        } else {
            None
        };
        let signature = match refused {
            Some(reason) => Err(reason.to_string()),
            None => self.signature(&f.params, f.return_type.as_deref()),
        };
        let mut body = Body::new(name);
        if let Some(b) = &f.body {
            body.visit_function_body(b);
        }
        self.found(name, f.span, signature, body)
    }

    fn arrow(&self, name: &str, f: &ArrowFunctionExpression) -> Found {
        let signature = if f.r#async {
            Err("it is async".to_string())
        } else if f.type_parameters.is_some() {
            Err("it is generic".to_string())
        } else {
            self.signature(&f.params, f.return_type.as_deref())
        };
        let mut body = Body::new(name);
        body.arrow_body(&f.body);
        self.found(name, f.span, signature, body)
    }

    fn variables(&self, v: &VariableDeclaration) -> Vec<(String, Found)> {
        let mut out = Vec::new();
        for d in &v.declarations {
            let BindingPattern::BindingIdentifier(id) = &d.id else {
                continue;
            };
            let name = id.name.as_str();
            let mut found = match &d.init {
                Some(Expression::ArrowFunctionExpression(f)) => self.arrow(name, f),
                Some(Expression::FunctionExpression(f)) => self.function(name, f),
                _ => continue,
            };
            if !v.kind.is_const() {
                found.signature = Err("it is a variable that can be given another function".into());
            }
            out.push((name.to_string(), found));
        }
        out
    }

    fn signature(
        &self,
        params: &FormalParameters,
        returns: Option<&TSTypeAnnotation>,
    ) -> Result<Signature, String> {
        if params.rest.is_some() {
            return Err("it takes any number of arguments".into());
        }
        let mut out = Vec::new();
        for p in &params.items {
            let BindingPattern::BindingIdentifier(id) = &p.pattern else {
                return Err("it takes a parameter apart".into());
            };
            let name = id.name.as_str();
            if p.optional || p.initializer.is_some() {
                return Err(format!(
                    "parameter `{name}` is optional; a port takes every argument"
                ));
            }
            let what = format!("parameter `{name}`");
            let ty = self.annotated(p.type_annotation.as_deref(), &what)?;
            if ty == Type::Unit {
                return Err(format!("{what} is always undefined"));
            }
            out.push(Param {
                name: name.to_string(),
                ty,
            });
        }
        Ok(Signature {
            params: out,
            returns: self.annotated(returns, "the return value")?,
        })
    }

    fn annotated(&self, annotation: Option<&TSTypeAnnotation>, what: &str) -> Result<Type, String> {
        match annotation {
            None => Err(format!("{what} has no type annotation")),
            Some(a) => self.type_of(&a.type_annotation, what),
        }
    }

    fn type_of(&self, t: &TSType, what: &str) -> Result<Type, String> {
        let list = |element: &TSType| {
            Type::list_of(self.type_of(element, what)?).map_err(|e| format!("{what}: {e}"))
        };
        match t {
            TSType::TSBooleanKeyword(_) => Ok(Type::Bool),
            TSType::TSNumberKeyword(_) => Ok(Type::Float),
            TSType::TSStringKeyword(_) => Ok(Type::Str),
            TSType::TSVoidKeyword(_) | TSType::TSUndefinedKeyword(_) => Ok(Type::Unit),
            TSType::TSParenthesizedType(p) => self.type_of(&p.type_annotation, what),
            TSType::TSArrayType(a) => list(&a.element_type),
            TSType::TSTypeOperatorType(o) if o.operator == TSTypeOperatorOperator::Readonly => {
                self.type_of(&o.type_annotation, what)
            }
            TSType::TSTypeReference(r) => {
                let name = match &r.type_name {
                    TSTypeName::IdentifierReference(id) => id.name.as_str(),
                    _ => "",
                };
                match r.type_arguments.as_deref() {
                    Some(args)
                        if ["Array", "ReadonlyArray"].contains(&name) && args.params.len() == 1 =>
                    {
                        list(&args.params[0])
                    }
                    _ => Err(self.refuse(t, what)),
                }
            }
            _ => Err(self.refuse(t, what)),
        }
    }

    fn refuse(&self, t: &TSType, what: &str) -> String {
        let span = t.span();
        let text = &self.0[span.start as usize..span.end as usize];
        format!("{what} has type `{text}`, which can't cross")
    }
}

/// What a function's body does that a port has to know.
struct Body {
    own: String,
    effects: Vec<String>,
    loops: bool,
    constants: Constants,
    negative: bool,
}

impl Body {
    fn new(own: &str) -> Self {
        Body {
            own: own.to_string(),
            effects: Vec::new(),
            loops: false,
            constants: Constants::default(),
            negative: false,
        }
    }

    fn arrow_body(&mut self, body: &ArrowFunctionBody) {
        match body {
            ArrowFunctionBody::FunctionBody(b) => self.visit_function_body(b),
            other => {
                if let Some(e) = other.as_expression() {
                    self.visit_expression(e);
                }
            }
        }
    }

    fn effect(&mut self, what: &str) {
        if !self.effects.iter().any(|e| e == what) {
            self.effects.push(what.to_string());
        }
    }
}

impl<'a> Visit<'a> for Body {
    fn visit_function_body(&mut self, body: &FunctionBody<'a>) {
        walk::walk_function_body(self, body);
    }

    fn visit_statement(&mut self, s: &Statement<'a>) {
        self.loops |= s.is_iteration_statement();
        walk::walk_statement(self, s);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Expression::Identifier(id) = &call.callee {
            self.loops |= id.name.as_str() == self.own;
        }
        if let Some(member) = call.callee.as_member_expression() {
            let name = member.static_property_name().and_then(|n| n.as_str());
            // Methods that call a function for each element.
            const EACH: [&str; 11] = [
                "map",
                "filter",
                "reduce",
                "reduceRight",
                "forEach",
                "some",
                "every",
                "find",
                "findIndex",
                "flatMap",
                "sort",
            ];
            self.loops |= name.is_some_and(|n| EACH.contains(&n));
            if let Expression::Identifier(id) = member.object()
                && id.name == "Math"
                && name == Some("random")
            {
                self.effect("draws random numbers");
            }
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_identifier_reference(&mut self, id: &IdentifierReference<'a>) {
        match id.name.as_str() {
            "console" => self.effect("prints"),
            "process" | "Deno" | "Bun" => self.effect("uses the process"),
            "Date" | "performance" => self.effect("may read the clock"),
            "crypto" => self.effect("draws random numbers"),
            "fetch" | "XMLHttpRequest" | "WebSocket" => self.effect("uses the network"),
            "document" | "window" | "localStorage" => self.effect("uses the browser"),
            "eval" | "Function" => self.effect("runs code from text"),
            _ => {}
        }
    }

    fn visit_unary_expression(&mut self, e: &UnaryExpression<'a>) {
        let flip = e.operator.as_str() == "-"
            && matches!(
                e.argument,
                Expression::NumericLiteral(_) | Expression::UnaryExpression(_)
            );
        let outer = self.negative;
        if flip {
            self.negative = !self.negative;
        } else {
            self.negative = false;
        }
        walk::walk_unary_expression(self, e);
        self.negative = outer;
    }

    fn visit_numeric_literal(&mut self, n: &NumericLiteral<'a>) {
        let value = if self.negative { -n.value } else { n.value };
        if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0 {
            self.constants.ints.push(value as i64);
        }
    }

    fn visit_string_literal(&mut self, s: &StringLiteral<'a>) {
        // Half of a surrogate pair is no text that a case can hold.
        self.constants
            .strings
            .extend(s.value.as_str().map(str::to_string));
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Function, Plan};
    use super::*;

    fn plans(text: &str) -> Vec<(String, Plan, String)> {
        read(Path::new("a.ts"), text)
            .unwrap()
            .into_iter()
            .map(Function::from)
            .map(|f| (f.name, f.plan, f.reason.unwrap_or_default()))
            .collect()
    }

    #[test]
    fn each_export_gets_a_plan_or_a_reason() {
        let found = plans(
            r#"
export function half(n: number): number { return n / 2 }
export const words = (text: string): readonly string[] => text.split(' ')
export const both = (a: boolean, b: boolean): boolean => a && b
export function log(text: string): void { console.log(text) }
export function draw(n: number): number { return Math.random() * n }
export function stamp(n: number): number { return Date.now() + n }
export function maybe(n?: number): number { return n ?? 0 }
export function open(o: { a: number }): number { return o.a }
export function same<T>(x: T): T { return x }
export function over(n: number): number
export function over(n: string): number
export function over(n: any): number { return 0 }
export async function later(n: number): Promise<number> { return n }
export let loose = (n: number): number => n
function inner(xs: Array<number>): number { return xs.length }
function hidden(n: number): number { return n }
export { inner as outer }
export default function main(n: number): number { for (;;) { return n } }
"#,
        );
        let expect = [
            ("half", Plan::Replay, ""),
            ("words", Plan::Replay, ""),
            ("both", Plan::Prove, ""),
            ("log", Plan::Stay, "prints"),
            ("draw", Plan::Stay, "random"),
            ("stamp", Plan::Stay, "clock"),
            ("maybe", Plan::Stay, "optional"),
            ("open", Plan::Stay, "{ a: number }"),
            ("same", Plan::Stay, "generic"),
            ("over", Plan::Stay, "overloaded"),
            ("later", Plan::Stay, "async"),
            ("loose", Plan::Stay, "another function"),
            ("outer", Plan::Replay, ""),
            ("default", Plan::Replay, ""),
        ];
        assert_eq!(found.len(), expect.len(), "{found:?}");
        for ((name, plan, reason), (n, p, r)) in found.iter().zip(expect) {
            assert_eq!((name.as_str(), *plan), (n, p), "{reason}");
            assert!(
                reason.contains(r) && reason.is_empty() == r.is_empty(),
                "{n}: {reason}"
            );
        }
    }

    #[test]
    fn a_file_that_does_not_parse_is_an_error() {
        assert!(read(Path::new("a.ts"), "export function (").is_err());
    }
}
