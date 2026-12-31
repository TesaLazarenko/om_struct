#!/usr/bin/env python3
# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
"""Writes the groups and access rights of all files of data, as plain Python reads them.

usage: records.py OUTPUT DIRECTORY_WITH_MODULES...

It stops at the first form of a record that it does not know, so a new one is noticed.
"""

import ast
import csv
import re
import sys
from pathlib import Path
from xml.parsers import expat

MODELS = {
    "res.groups",
    "ir.model.access",
    "ir.rule",
    "ir.access",
    "res.groups.privilege",
    "ir.module.category",
}
LINKS = {"implied_ids", "implied_by_ids", "groups", "rule_groups"}
DOMAINS = {("ir.rule", "domain_force"), ("ir.access", "domain")}
CONTAINERS = {"odoo", "openerp", "data"}


class Node:
    def __init__(self, tag, attributes, line):
        self.tag = tag
        self.attributes = attributes
        self.first = self.last = line
        self.children = []
        self.text = ""
        self.has_more = False

    def get(self, name):
        return self.attributes.get(name)


def read_xml(content):
    parser = expat.ParserCreate()
    stack = [Node("", {}, 0)]

    def start(tag, attributes):
        node = Node(tag, attributes, parser.CurrentLineNumber)
        stack[-1].children.append(node)
        stack[-1].has_more = True
        stack.append(node)

    def end(_tag):
        stack.pop().last = parser.CurrentLineNumber

    def text(part):
        if not stack[-1].has_more:
            stack[-1].text += part

    def comment(_text):
        stack[-1].has_more = True

    parser.StartElementHandler = start
    parser.EndElementHandler = end
    parser.CharacterDataHandler = text
    parser.CommentHandler = comment
    parser.Parse(content, True)
    return stack[0].children[0]


class Module:
    def __init__(self, path, output):
        self.path = path
        self.name = path.name
        self.output = output

    def read(self):
        manifest = ast.literal_eval((self.path / "__manifest__.py").read_text("utf-8"))
        for name in manifest.get("data") or []:
            path = self.path / name
            if not path.exists():
                self.line("missing", self.name, name)
            elif path.suffix == ".csv" and path.stem.split("-")[0] in MODELS:
                self.csv(path, path.stem.split("-")[0])
            elif path.suffix == ".xml":
                content = path.read_bytes()
                if any(model.encode() in content for model in MODELS):
                    self.container(read_xml(content), path)

    def line(self, *parts):
        escaped = (
            str(part).replace("\\", "\\\\").replace("\n", "\\n").replace("\t", "\\t").replace("\r", "\\r")
            for part in parts
        )
        print("\t".join(escaped), file=self.output)

    def record(self, path, model, xmlid, action, first, last):
        self.line("record", self.name, path.relative_to(self.path), model, xmlid, action, first, last)

    def full(self, xmlid):
        return xmlid if "." in xmlid else f"{self.name}.{xmlid}"

    def field(self, model, name, kind, value, line):
        if kind == "text" and (model, name) in DOMAINS:
            ast.parse(value.strip() or "[]", mode="eval")
        self.line("field", name, kind, value, line)

    def csv(self, path, model):
        with path.open(encoding="utf-8-sig", newline="") as file:
            rows = csv.reader(file)
            header = next(rows)
            last = rows.line_num
            for row in rows:
                first, last = last + 1, rows.line_num
                if any(row):
                    self.row(path, model, dict(zip(header, row)), first, last)

    def row(self, path, model, cells, first, last):
        self.record(path, model, self.full(cells["id"].strip()), "record", first, last)
        for name, cell in cells.items():
            name, _, part = name.strip().replace("/", ":").partition(":")
            if name == "id":
                continue
            if part not in ("", "id"):
                raise ValueError(f"{path}: unknown column {name}:{part}")
            if part == "id" and name in LINKS:
                ids = [self.full(xmlid.strip()) for xmlid in cell.split(",") if xmlid.strip()]
                self.field(model, name, "commands", "set " + ",".join(ids), first)
            elif part == "id" and cell.strip():
                self.field(model, name, "ref", self.full(cell.strip()), first)
            elif part == "id":
                self.field(model, name, "value", None, first)
            else:
                self.field(model, name, "text", cell, first)

    def container(self, node, path):
        for child in node.children:
            model = child.get("model")
            if child.tag in CONTAINERS:
                self.container(child, path)
            elif model not in MODELS:
                continue
            elif child.tag == "record":
                self.record(path, model, self.full(child.get("id")), "record", child.first, child.last)
                for field in child.children:
                    self.xml_field(model, field)
            elif child.tag == "function" and child.get("name") == "write":
                self.write(path, model, child)
            else:
                raise ValueError(f"{path}:{child.first}: unknown <{child.tag}>")

    def write(self, path, model, node):
        records, values = (ast.parse(child.get("eval").strip(), mode="eval").body for child in node.children)
        for record in records.elts:
            self.record(path, model, self.reference(record), "write", node.first, node.last)
            for name, value in zip(values.keys, values.values):
                self.field(model, name.value, *self.value(value), node.first)

    def xml_field(self, model, node):
        if node.tag != "field" or node.children:
            raise ValueError(f"line {node.first}: unknown <{node.tag}> in a record")
        name = node.get("name")
        if search := node.get("search"):
            [(field, operator, value)] = ast.literal_eval(search)
            if (field, operator) != ("model", "="):
                raise ValueError(f"line {node.first}: unknown search {search}")
            self.field(model, name, "search", value, node.first)
        elif reference := node.get("ref"):
            self.field(model, name, "ref", self.full(reference), node.first)
        elif (text := node.get("eval")) is not None:
            tree = ast.parse(text.strip(), mode="eval").body
            self.field(model, name, *self.value(tree), node.first)
        else:
            self.field(model, name, "text", node.text, node.first)

    def reference(self, tree):
        match tree:
            case ast.Call(func=ast.Name("ref"), args=[ast.Constant(str(xmlid))], keywords=[]):
                return self.full(xmlid)
        raise ValueError(f"not a reference: {ast.unparse(tree)}")

    def value(self, tree):
        try:
            value = ast.literal_eval(tree)
            return ("text", value) if isinstance(value, str) else ("value", value)
        except ValueError:
            pass
        match tree:
            case ast.Call(func=ast.Name("ref")):
                return "ref", self.reference(tree)
            case ast.List(items):
                return "commands", ";".join(map(self.command, items))
            case ast.Attribute(ast.Call(func=ast.Attribute(ast.Attribute(ast.Call(func=ast.Name("obj")))))):
                return "computed", ""
        raise ValueError(f"unknown expression {ast.unparse(tree)}")

    def command(self, tree):
        numbers = {3: "unlink", 4: "link", 5: "clear", 6: "set"}
        match tree:
            case ast.Call(func=ast.Attribute(ast.Name("Command"), name), args=arguments):
                pass
            case ast.Tuple([ast.Constant(int(number)), *arguments]):
                name = numbers[number]
                if number == 6:
                    arguments = arguments[1:]
            case _:
                raise ValueError(f"unknown command {ast.unparse(tree)}")
        if name == "clear":
            return name
        if name == "set":
            return "set " + ",".join(map(self.reference, arguments[0].elts))
        if name in ("link", "unlink"):
            return f"{name} {self.reference(arguments[0])}"
        raise ValueError(f"unknown command {name}")


def main():
    output, *folders = sys.argv[1:]
    seen = set()
    with open(output, "w", encoding="utf-8") as file:
        for folder in folders:
            for manifest in sorted(Path(folder).glob("*/__manifest__.py")):
                path = manifest.parent
                if path.name not in seen and re.fullmatch(r"[^.]+", path.name):
                    seen.add(path.name)
                    Module(path, file).read()


main()
