# frozen_string_literal: true

# What a generated JSON-RPC project uses of `dry-types` and `dry-struct`. It refuses only the
# member `refused`.
module Dry
  class AnyType
    def self.method_missing(*, **) = self
    def self.const_missing(_name) = self
    def self.respond_to_missing?(*) = true
  end

  class Struct
    Error = Class.new(StandardError)

    def self.attribute(name, _type = nil) = define_method(name) { @values[name] }
    def self.method_missing(*, **) = self
    def self.respond_to_missing?(*) = true

    def initialize(values)
      if values.key?(:refused)
        raise Error, "true (TrueClass) has invalid type for :refused violates constraints (the stand-in)"
      end

      @values = values
    end

    def to_h = @values
  end

  def self.Types
    Module.new do
      def self.included(types)
        types.define_singleton_method(:const_missing) { |_name| AnyType }
        types.define_singleton_method(:method_missing) { |*, **| AnyType }
      end
    end
  end
end
