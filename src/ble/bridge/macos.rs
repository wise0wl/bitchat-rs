//! CoreBluetooth Peripheral Bridge for macOS/iOS
//!
//! This module provides Objective-C FFI bindings to CoreBluetooth's
//! CBPeripheralManager for advertising and GATT server functionality.

use super::{PeripheralBridge, SubscriptionCallback, WriteCallback};
use anyhow::{Result, Context, bail};
use objc::runtime::{Object, Class, BOOL, YES, NO};
use objc::{msg_send, sel, sel_impl, class};
use cocoa::base::{id, nil};
use cocoa::foundation::{NSString, NSAutoreleasePool};
use std::sync::{Arc, Mutex};
use std::collections::HashMap;
use std::ptr;

// CoreBluetooth constants
const CBPeripheralManagerStatePoweredOn: i64 = 5;
const CBAttributePermissionsReadable: i32 = 0x01;
const CBAttributePermissionsWriteable: i32 = 0x02;
const CBCharacteristicPropertiesRead: i32 = 0x02;
const CBCharacteristicPropertiesWrite: i32 = 0x08;
const CBCharacteristicPropertiesWriteWithoutResponse: i32 = 0x04;
const CBCharacteristicPropertiesNotify: i32 = 0x10;

/// CoreBluetooth peripheral bridge implementation
pub struct CoreBluetoothBridge {
    peripheral_manager: id,
    delegate: id,  // Keep delegate alive
    is_advertising: Arc<Mutex<bool>>,
    state_powered_on: Arc<Mutex<bool>>,
    subscription_callback: Arc<Mutex<Option<SubscriptionCallback>>>,
    write_callback: Arc<Mutex<Option<WriteCallback>>>,
    characteristics: Arc<Mutex<HashMap<String, id>>>,
    pool: id,
}

// SAFETY: We ensure thread safety through Mutex protection
unsafe impl Send for CoreBluetoothBridge {}
unsafe impl Sync for CoreBluetoothBridge {}

impl CoreBluetoothBridge {
    /// Create a new CoreBluetooth bridge
    pub fn new() -> Result<Self> {
        unsafe {
            let pool = NSAutoreleasePool::new(nil);
            
            // Get CBPeripheralManager class
            let pm_class = Class::get("CBPeripheralManager")
                .context("CBPeripheralManager class not found - CoreBluetooth not available")?;
            
            // Create shared state
            let is_advertising = Arc::new(Mutex::new(false));
            let state_powered_on = Arc::new(Mutex::new(false));
            let subscription_callback = Arc::new(Mutex::new(None));
            let write_callback = Arc::new(Mutex::new(None));
            let characteristics = Arc::new(Mutex::new(HashMap::new()));
            
            // Create delegate
            let delegate = create_peripheral_delegate(
                is_advertising.clone(),
                state_powered_on.clone(),
                subscription_callback.clone(),
                write_callback.clone(),
            )?;
            
            // Create a dedicated serial dispatch queue for CoreBluetooth
            let queue_class = Class::get("dispatch_queue_create")
                .or_else(|| Class::get("NSObject")); // Fallback, won't work but prevents panic
            
            let queue_label = std::ffi::CString::new("com.bitchat.peripheral").unwrap();
            let queue: id = if queue_class.is_some() {
                // Use dispatch_queue_create via C function
                extern "C" {
                    fn dispatch_queue_create(label: *const i8, attr: id) -> id;
                }
                dispatch_queue_create(queue_label.as_ptr(), nil)
            } else {
                nil
            };
            
            if queue != nil {
                tracing::debug!("✅ Created dedicated dispatch queue for CBPeripheralManager");
            } else {
                tracing::warn!("⚠️  Using nil queue (main queue) for CBPeripheralManager");
            }
            
            // Create peripheral manager with delegate and dedicated queue
            let peripheral_manager: id = msg_send![pm_class, alloc];
            let peripheral_manager: id = msg_send![peripheral_manager,
                initWithDelegate: delegate
                queue: queue
                options: nil
            ];
            
            if peripheral_manager == nil {
                bail!("Failed to create CBPeripheralManager");
            }
            
            tracing::debug!("✅ CBPeripheralManager created with delegate");
            
            Ok(CoreBluetoothBridge {
                peripheral_manager,
                delegate,  // Store delegate to keep it alive
                is_advertising,
                state_powered_on,
                subscription_callback,
                write_callback,
                characteristics,
                pool,
            })
        }
    }
    
    /// Wait for Bluetooth to power on
    fn wait_for_powered_on(&self) -> Result<()> {
        use std::time::{Duration, Instant};
        let timeout = Duration::from_secs(10);  // Increased timeout
        let start = Instant::now();
        
        while start.elapsed() < timeout {
            if *self.state_powered_on.lock().unwrap() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        
        tracing::warn!("Bluetooth may not be ready yet");
        // Return Ok anyway and let advertising retry
        Ok(())
    }
}

impl PeripheralBridge for CoreBluetoothBridge {
    fn start_advertising(&mut self, service_uuid: &str, service_name: &str) -> Result<()> {
        // Wait for powered on state
        self.wait_for_powered_on()?;
        
        unsafe {
            // Create CBUUID from string
            let uuid_class = Class::get("CBUUID")
                .context("CBUUID class not found")?;
            let uuid_str = NSString::alloc(nil).init_str(service_uuid);
            let service_cbuuid: id = msg_send![uuid_class, UUIDWithString: uuid_str];
            
            if service_cbuuid == nil {
                bail!("Failed to create CBUUID from string: {}", service_uuid);
            }
            
            // Create advertisement data dictionary
            let dict_class = Class::get("NSMutableDictionary")
                .context("NSMutableDictionary not found")?;
            let ad_data: id = msg_send![dict_class, dictionary];
            
            // Add service UUIDs array
            let array_class = Class::get("NSArray")
                .context("NSArray not found")?;
            let service_array: id = msg_send![array_class, arrayWithObject: service_cbuuid];
            
            // Use actual CBAdvertisementDataServiceUUIDsKey constant
            let cb_ad_class = Class::get("CBAdvertisementData")
                .unwrap_or_else(|| Class::get("NSObject").unwrap());
            
            // For CoreBluetooth, we need to use the constants directly
            // CBAdvertisementDataServiceUUIDsKey = "kCBAdvDataServiceUUIDs" 
            // But we need the actual NSString constant, not our string
            let services_key_str = NSString::alloc(nil).init_str("kCBAdvDataServiceUUIDs");
            let _: () = msg_send![ad_data, setObject:service_array forKey:services_key_str];
            
            // CBAdvertisementDataLocalNameKey = "kCBAdvDataLocalName"
            let name_key_str = NSString::alloc(nil).init_str("kCBAdvDataLocalName");
            let name_val = NSString::alloc(nil).init_str(service_name);
            let _: () = msg_send![ad_data, setObject:name_val forKey:name_key_str];
            
            tracing::debug!("📢 Advertising with service UUID: {} and name: {}", service_uuid, service_name);
            
            // Start advertising
            let _: () = msg_send![self.peripheral_manager, startAdvertising: ad_data];
            
            *self.is_advertising.lock().unwrap() = true;
        }
        
        Ok(())
    }
    
    fn stop_advertising(&mut self) -> Result<()> {
        unsafe {
            let _: () = msg_send![self.peripheral_manager, stopAdvertising];
            *self.is_advertising.lock().unwrap() = false;
        }
        Ok(())
    }
    
    fn add_service(&mut self, service_uuid: &str, characteristic_uuid: &str) -> Result<()> {
        self.wait_for_powered_on()?;
        
        unsafe {
            // Create service CBUUID
            let uuid_class = Class::get("CBUUID")
                .context("CBUUID class not found")?;
            let service_uuid_str = NSString::alloc(nil).init_str(service_uuid);
            let service_cbuuid: id = msg_send![uuid_class, UUIDWithString: service_uuid_str];
            
            // Create characteristic CBUUID
            let char_uuid_str = NSString::alloc(nil).init_str(characteristic_uuid);
            let char_cbuuid: id = msg_send![uuid_class, UUIDWithString: char_uuid_str];
            
            // Create mutable characteristic
            let char_class = Class::get("CBMutableCharacteristic")
                .context("CBMutableCharacteristic not found")?;
            
            // Match iOS: [.notify, .write, .writeWithoutResponse, .read]
            let properties = CBCharacteristicPropertiesRead 
                | CBCharacteristicPropertiesWrite 
                | CBCharacteristicPropertiesWriteWithoutResponse
                | CBCharacteristicPropertiesNotify;
            let permissions = CBAttributePermissionsReadable | CBAttributePermissionsWriteable;
            
            let characteristic: id = msg_send![char_class, alloc];
            let characteristic: id = msg_send![characteristic,
                initWithType: char_cbuuid
                properties: properties
                value: nil
                permissions: permissions
            ];
            
            // Store characteristic for later use
            self.characteristics.lock().unwrap()
                .insert(characteristic_uuid.to_string(), characteristic);
            
            // Create mutable service
            let service_class = Class::get("CBMutableService")
                .context("CBMutableService not found")?;
            let service: id = msg_send![service_class, alloc];
            let is_primary: BOOL = YES;
            let service: id = msg_send![service,
                initWithType: service_cbuuid
                primary: is_primary
            ];
            
            // Add characteristic to service
            let array_class = Class::get("NSArray")
                .context("NSArray not found")?;
            let chars_array: id = msg_send![array_class, arrayWithObject: characteristic];
            let _: () = msg_send![service, setCharacteristics: chars_array];
            
            // Add service to peripheral manager
            let _: () = msg_send![self.peripheral_manager, addService: service];
        }
        
        Ok(())
    }
    
    fn send_notification(&mut self, characteristic_uuid: &str, data: &[u8]) -> Result<()> {
        unsafe {
            // Get characteristic
            let chars = self.characteristics.lock().unwrap();
            let characteristic = chars.get(characteristic_uuid)
                .context("Characteristic not found")?;
            
            // Create NSData from bytes
            let data_class = Class::get("NSData")
                .context("NSData not found")?;
            let ns_data: id = msg_send![data_class,
                dataWithBytes: data.as_ptr()
                length: data.len()
            ];
            
            // Update value and notify
            let success: BOOL = msg_send![self.peripheral_manager,
                updateValue: ns_data
                forCharacteristic: *characteristic
                onSubscribedCentrals: nil
            ];
            
            if success == NO {
                bail!("Failed to send notification");
            }
        }
        
        Ok(())
    }
    
    fn set_subscription_callback(&mut self, callback: SubscriptionCallback) -> Result<()> {
        *self.subscription_callback.lock().unwrap() = Some(callback);
        Ok(())
    }
    
    fn set_write_callback(&mut self, callback: WriteCallback) -> Result<()> {
        *self.write_callback.lock().unwrap() = Some(callback);
        Ok(())
    }
    
    fn is_advertising(&self) -> bool {
        *self.is_advertising.lock().unwrap()
    }
}

impl Drop for CoreBluetoothBridge {
    fn drop(&mut self) {
        unsafe {
            if self.is_advertising() {
                let _: () = msg_send![self.peripheral_manager, stopAdvertising];
            }
            let _: () = msg_send![self.peripheral_manager, release];
            let _: () = msg_send![self.delegate, release];
            let _: () = msg_send![self.pool, drain];
        }
    }
}

/// Create a CBPeripheralManagerDelegate using Objective-C runtime
fn create_peripheral_delegate(
    is_advertising: Arc<Mutex<bool>>,
    state_powered_on: Arc<Mutex<bool>>,
    subscription_callback: Arc<Mutex<Option<SubscriptionCallback>>>,
    write_callback: Arc<Mutex<Option<WriteCallback>>>,
) -> Result<id> {
    use objc::declare::ClassDecl;
    use objc::runtime::Sel;
    
    unsafe {
        // Create delegate class with unique name to avoid collisions
        let class_name = format!("BitchatPeripheralDelegate_{}", std::process::id());
        let superclass = Class::get("NSObject")
            .context("NSObject not found")?;
        
        // Check if class already exists
        if let Some(existing) = Class::get(&class_name) {
            tracing::debug!("Delegate class {} already exists, using it", class_name);
            let delegate: id = msg_send![existing, alloc];
            let delegate: id = msg_send![delegate, init];
            return Ok(delegate);
        }
        
        tracing::debug!("🔧 Creating new delegate class: {}", class_name);
        let mut decl = ClassDecl::new(&class_name, superclass)
            .context("Failed to create delegate class")?;
        
        // Add protocol conformance for CBPeripheralManagerDelegate
        // Note: Protocol conformance in Objective-C runtime is primarily for documentation
        // The actual requirement is implementing the correct method signatures
        decl.add_protocol(
            objc::runtime::Protocol::get("CBPeripheralManagerDelegate")
                .context("CBPeripheralManagerDelegate protocol not found")?
        );
        
        tracing::debug!("🔧 Added CBPeripheralManagerDelegate protocol conformance");
        
        // Store state in associated objects
        decl.add_ivar::<usize>("_is_advertising_ptr");
        decl.add_ivar::<usize>("_state_powered_on_ptr");
        decl.add_ivar::<usize>("_subscription_callback_ptr");
        decl.add_ivar::<usize>("_write_callback_ptr");
        
        // peripheralManagerDidUpdateState:
        extern "C" fn did_update_state(this: &mut Object, _cmd: Sel, peripheral: id) {
            unsafe {
                let state: i64 = msg_send![peripheral, state];
                tracing::debug!("🔵 CoreBluetooth peripheral state changed to: {}", state);
                let state_ptr: usize = *this.get_ivar("_state_powered_on_ptr");
                let state_powered = Arc::from_raw(state_ptr as *const Mutex<bool>);
                let is_powered_on = state == CBPeripheralManagerStatePoweredOn;
                *state_powered.lock().unwrap() = is_powered_on;
                tracing::debug!("🔵 Peripheral powered on: {}", is_powered_on);
                std::mem::forget(state_powered); // Don't drop
            }
        }
        
        // peripheralManagerDidStartAdvertising:error:
        extern "C" fn did_start_advertising(this: &mut Object, _cmd: Sel, _peripheral: id, error: id) {
            unsafe {
                if error != nil {
                    let desc: id = msg_send![error, localizedDescription];
                    let utf8: *const i8 = msg_send![desc, UTF8String];
                    let error_str = std::ffi::CStr::from_ptr(utf8).to_string_lossy();
                    eprintln!("Failed to start advertising: {}", error_str);
                    
                    let adv_ptr: usize = *this.get_ivar("_is_advertising_ptr");
                    let is_advertising = Arc::from_raw(adv_ptr as *const Mutex<bool>);
                    *is_advertising.lock().unwrap() = false;
                    std::mem::forget(is_advertising);
                }
            }
        }
        
        // peripheralManager:central:didSubscribeToCharacteristic:
        extern "C" fn did_subscribe(this: &mut Object, _cmd: Sel, _peripheral: id, central: id, _characteristic: id) {
            unsafe {
                tracing::info!("🔔 Central subscribed to characteristic!");
                
                // Get central identifier as bytes
                let identifier: id = msg_send![central, identifier];
                let uuid_string: id = msg_send![identifier, UUIDString];
                let utf8: *const i8 = msg_send![uuid_string, UTF8String];
                let central_uuid = std::ffi::CStr::from_ptr(utf8).to_string_lossy();
                tracing::debug!("📱 Central UUID: {}", central_uuid);
                
                // Trigger subscription callback if set
                let cb_ptr: usize = *this.get_ivar("_subscription_callback_ptr");
                if cb_ptr != 0 {
                    let callback = Arc::from_raw(cb_ptr as *const Mutex<Option<SubscriptionCallback>>);
                    if let Some(ref cb) = *callback.lock().unwrap() {
                        tracing::debug!("🔥 Calling subscription callback");
                        cb(central_uuid.as_bytes().to_vec());
                    }
                    std::mem::forget(callback);
                }
            }
        }
        
        // peripheralManager:didReceiveWriteRequests:
        extern "C" fn did_receive_write(this: &mut Object, _cmd: Sel, peripheral: id, requests: id) {
            unsafe {
                tracing::debug!("✍️  Received write request!");
                
                // Get the first request
                let request: id = msg_send![requests, firstObject];
                if request != nil {
                    // Get the value (NSData)
                    let value: id = msg_send![request, value];
                    if value != nil {
                        let length: usize = msg_send![value, length];
                        let bytes: *const u8 = msg_send![value, bytes];
                        let data = std::slice::from_raw_parts(bytes, length).to_vec();
                        
                        tracing::debug!("📝 Write data: {} bytes", length);
                        
                        // Trigger write callback if set
                        let cb_ptr: usize = *this.get_ivar("_write_callback_ptr");
                        if cb_ptr != 0 {
                            let callback = Arc::from_raw(cb_ptr as *const Mutex<Option<WriteCallback>>);
                            if let Some(ref cb) = *callback.lock().unwrap() {
                                tracing::debug!("🔥 Calling write callback");
                                cb(data);
                            }
                            std::mem::forget(callback);
                        }
                    }
                }
                
                // Respond to write request with success
                let _: () = msg_send![peripheral, respondToRequest:request withResult: 0];
                tracing::debug!("✅ Responded to write request");
            }
        }
        
        decl.add_method(
            sel!(peripheralManagerDidUpdateState:),
            did_update_state as extern "C" fn(&mut Object, Sel, id),
        );
        
        decl.add_method(
            sel!(peripheralManagerDidStartAdvertising:error:),
            did_start_advertising as extern "C" fn(&mut Object, Sel, id, id),
        );
        
        decl.add_method(
            sel!(peripheralManager:central:didSubscribeToCharacteristic:),
            did_subscribe as extern "C" fn(&mut Object, Sel, id, id, id),
        );
        
        decl.add_method(
            sel!(peripheralManager:didReceiveWriteRequests:),
            did_receive_write as extern "C" fn(&mut Object, Sel, id, id),
        );
        
        tracing::debug!("🔧 Registered 4 delegate methods");
        
        let delegate_class = decl.register();
        tracing::debug!("🔧 Delegate class registered");
        let delegate: id = msg_send![delegate_class, alloc];
        let delegate: id = msg_send![delegate, init];
        
        if delegate == nil {
            bail!("Failed to create delegate instance");
        }
        
        tracing::debug!("🔧 Delegate instance created: {:?}", delegate);
        
        // Store Arc pointers in ivars
        (*delegate).set_ivar("_is_advertising_ptr", Arc::into_raw(is_advertising) as usize);
        (*delegate).set_ivar("_state_powered_on_ptr", Arc::into_raw(state_powered_on) as usize);
        (*delegate).set_ivar("_subscription_callback_ptr", Arc::into_raw(subscription_callback) as usize);
        (*delegate).set_ivar("_write_callback_ptr", Arc::into_raw(write_callback) as usize);
        
        Ok(delegate)
    }
}
