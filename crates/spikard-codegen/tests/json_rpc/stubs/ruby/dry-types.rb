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

    # The message that dry-struct builds, for the first member of each Hash below `name`.
    def self.refusal(name, value)
      head = "#{value.inspect} (#{value.class}) has invalid type for :#{name} violates constraints"
      return "#{head} (the stand-in)" unless value.is_a?(Hash)

      inner = value.empty? ? ':name is missing in Hash input' : refusal(*value.first)
      "#{head} ([Inner.new] #{inner} failed)"
    end

    def initialize(values)
      raise Error, Struct.refusal(:refused, values[:refused]) if values.key?(:refused)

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
