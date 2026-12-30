# frozen_string_literal: true

# Print what each Ruby file named on the command line declares, as Ruby's own parser sees it.

require 'json'
require 'prism'

# Collects the declarations and string literals of one Ruby file.
class Report
  # The keys Ruby acts on. Prism lists every comment of the form `key: value`.
  MAGIC_COMMENTS = %w[
    coding
    encoding
    frozen_string_literal
    shareable_constant_value
    warn_indent
    warn_past_scope
  ].freeze

  def initialize(path)
    @declarations = []
    @strings = []
    result = Prism.parse_file(path)
    raise "#{path}: #{result.errors.map(&:inspect).join("\n")}" unless result.success?

    result.magic_comments.each { |comment| magic_comment(comment) }
    result.value.statements.body.each { |node| declaration(node) }
  end

  def to_h = { declarations: @declarations, strings: @strings }

  private

  def magic_comment(comment)
    key = comment.key.downcase.tr('-', '_')
    @declarations << "unexpected magic comment #{key}" if MAGIC_COMMENTS.include?(key)
  end

  def declaration(node)
    case node
    in Prism::ClassNode | Prism::ModuleNode
      type(node)
    in Prism::DefNode
      function(node)
    else
      unexpected(node)
    end
  end

  def type(node)
    name = node.constant_path.slice
    @declarations << "type #{name}"
    (node.body&.body || []).each { |member| member(name, member) }
  end

  def function(node)
    parameters = (node.parameters&.requireds || []).map(&:name)
    @declarations << "function #{node.name}(#{parameters.join(', ')})"
    node.body.body.each do |statement|
      statement.is_a?(Prism::ArrayNode) ? collect(statement.elements) : unexpected(statement)
    end
  end

  def member(type, node)
    case node
    in Prism::ConstantWriteNode
      @declarations << "member #{type}.#{node.name}"
      collect([node.value])
    in Prism::CallNode(name: :member, arguments: { arguments: [Prism::SymbolNode => name, *values] })
      @declarations << "member #{type}.#{name.unescaped}"
      collect(values)
    else
      unexpected(node)
    end
  end

  def collect(nodes)
    nodes.each { |node| node.is_a?(Prism::StringNode) ? @strings << node.unescaped : unexpected(node) }
  end

  def unexpected(node)
    @declarations << "unexpected #{node.class.name}"
  end
end

puts(JSON.generate(ARGV.map { |path| Report.new(path).to_h }))
