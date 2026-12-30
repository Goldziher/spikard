# frozen_string_literal: true

# Handlers for `testing_data/openrpc_schemas/user_service.json`: a service with one user.

require_relative 'routes'

module Handlers
  USER_ID = '550e8400-e29b-41d4-a716-446655440000'

  module_function

  def users_list(_params)
    raise Routes::JsonRpcError.not_implemented('users.list')
  end

  def users_get_by_id(params)
    raise Routes::JsonRpcError.new(-32_001, 'User not found') unless params.userId == USER_ID

    User.new(id: USER_ID, email: 'ada@example.com', name: 'Ada', role: 'admin', status: 'active')
  end

  def users_create(_params)
    raise Routes::JsonRpcError.not_implemented('users.create')
  end

  def users_update(_params)
    raise Routes::JsonRpcError.not_implemented('users.update')
  end

  def users_delete(_params)
    raise Routes::JsonRpcError.not_implemented('users.delete')
  end

  def users_update_profile(_params)
    raise Routes::JsonRpcError.not_implemented('users.updateProfile')
  end

  def users_change_password(_params)
    raise Routes::JsonRpcError.not_implemented('users.changePassword')
  end

  def users_send_verification_email(_params)
    raise Routes::JsonRpcError.not_implemented('users.sendVerificationEmail')
  end
end

APP = Routes.create_app(Handlers)

APP.run if $PROGRAM_NAME == __FILE__
