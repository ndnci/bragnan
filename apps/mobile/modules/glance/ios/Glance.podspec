Pod::Spec.new do |s|
  s.name = 'Glance'
  s.version = '1.0.0'
  s.summary = 'What the phone shows of Bragnan outside the app'
  s.description = s.summary
  s.license = 'Apache-2.0'
  s.author = 'The Bragnan contributors'
  s.homepage = 'https://github.com/ndnci/bragnan'
  s.platforms = { :ios => '16.4' }
  s.swift_version = '5.9'
  s.source = { git: '' }
  s.static_framework = true
  s.dependency 'ExpoModulesCore'
  s.frameworks = 'WatchConnectivity', 'WidgetKit'
  s.pod_target_xcconfig = { 'DEFINES_MODULE' => 'YES' }
  s.source_files = '**/*.swift'
end
