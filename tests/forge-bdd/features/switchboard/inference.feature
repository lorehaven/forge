@switchboard
Feature: Inference API
  As a user
  I want to manage model-server instances (bellows and vLLM)
  So that I can run models

  Background:
    Given switchboard API is available
    And I am authenticated

  Scenario: List instances
    When GET request is sent to "/api/v1/inference/list"
    Then response status should be 200
    And response should be a JSON array

  # `/instances` is the REST-shaped sibling of `/list`; both answer with the
  # same array, and a client that guessed the plural should not get a 404.
  Scenario: List instances under the REST path
    When GET request is sent to "/api/v1/inference/instances"
    Then response status should be 200
    And response should be a JSON array

  # What the client asks to decide which controls to draw.
  Scenario: A reader is told it cannot launch, stop or delete
    When GET request is sent to "/api/v1/inference/capabilities"
    Then response status should be 200
    And response content type should be "application/json"
    And response should contain "\"inference_management\":true"

  Scenario: List running models
    When GET request is sent to "/api/v1/models/running"
    Then response status should be 200
    And response should be a JSON array

  # @serial: the launch-then-stop scenarios (here and in permissions.feature)
  # share the switchboard process's mock instance registry and all bind the
  # same port, so running them concurrently makes one scenario's launch evict
  # another's before its stop-by-id lands.
  @serial
  Scenario: Launch and stop an instance on the default engine
    When POST request is sent to "/api/v1/inference/instances" with body:
      """
      {
        "model": "test-model",
        "host": "0.0.0.0",
        "port": 8001,
        "enable_prefix_caching": false
      }
      """
    Then response status should be 202
    And response should be a JSON object
    And response should contain "test-model"
    And response should contain "mock-"
    And response should contain "\"engine\":\"bellows\""
    When DELETE request is sent to "/api/v1/inference/instances/{last_id}"
    Then response status should be 200

  # Only vLLM runs on the CPU.
  @serial
  Scenario: Launch a vLLM instance on CPU
    When POST request is sent to "/api/v1/inference/instances" with body:
      """
      {
        "model": "cpu-model",
        "host": "0.0.0.0",
        "port": 8002,
        "enable_prefix_caching": false,
        "device": "cpu",
        "engine": "vllm"
      }
      """
    Then response status should be 202
    And response should be a JSON object
    And response should contain "cpu-model"
    And response should contain "cpu"
    When DELETE request is sent to "/api/v1/inference/instances/{last_id}"
    Then response status should be 200

  Scenario: Bellows on CPU is refused with the reason
    When POST request is sent to "/api/v1/inference/instances" with body:
      """
      {
        "model": "cpu-model",
        "host": "0.0.0.0",
        "port": 8003,
        "enable_prefix_caching": false,
        "device": "cpu",
        "engine": "bellows"
      }
      """
    Then response status should be 400
    And response should contain "bellows needs a GPU"

  # The paths before the rename stay for callers released against them.
  Scenario: The path before the rename still lists instances
    When GET request is sent to "/api/v1/vllm/instances"
    Then response status should be 200
    And response should be a JSON array

  Scenario: Stop non-existent instance
    When DELETE request is sent to "/api/v1/inference/instances/non-existent-id"
    Then response status should be 404

  Scenario: Launch instance with invalid data
    When POST request is sent to "/api/v1/inference/instances" with body:
      """
      {
        "model": "",
        "host": "0.0.0.0",
        "port": 8000,
        "enable_prefix_caching": false
      }
      """
    Then response status should be 400
