# frozen_string_literal: true

# Print the kinds of the declarations of each Ruby file named on the command line, without their names.

require 'json'
require 'prism'

DECLARATIONS = [Prism::ClassNode, Prism::ModuleNode, Prism::DefNode, Prism::ConstantWriteNode].freeze

def statements(node)
  body = node.is_a?(Prism::ProgramNode) ? node.statements : node.body
  body.is_a?(Prism::StatementsNode) ? body.body : []
end

def visit(node, found)
  found << node.class.name if DECLARATIONS.include?(node.class)
  case node
  when Prism::ProgramNode, Prism::ClassNode, Prism::ModuleNode
    statements(node).each { |child| found << "body #{child.class.name}" }
  end
  node.compact_child_nodes.each { |child| visit(child, found) }
end

def skeleton(path)
  result = Prism.parse_file(path)
  raise "#{path}: #{result.errors.map(&:inspect).join("\n")}" unless result.success?

  found = []
  visit(result.value, found)
  found.sort
end

puts(JSON.generate(ARGV.map { |path| skeleton(path) }))
