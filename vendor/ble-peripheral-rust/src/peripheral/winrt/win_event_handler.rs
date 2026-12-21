use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use crate::gatt::peripheral_event::{
    PeripheralEvent, PeripheralRequest, ReadRequestResponse, RequestResponse, WriteRequestResponse,
};
use crate::peripheral::winrt::win_utils::{
    buffer_to_vec, device_id_from_session, to_uuid, vec_to_buffer,
};
use tokio::sync::mpsc::Sender;
use tokio::sync::oneshot;
use uuid::Uuid;
use windows::core::IInspectable;
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattProtocolError, GattServiceProviderAdvertisementStatus, GattSubscribedClient,
};
use windows::Devices::Radios::{Radio, RadioState};
use windows::Foundation::Collections::IVectorView;
use windows::{
    Devices::Bluetooth::GenericAttributeProfile::{
        GattLocalCharacteristic, GattReadRequestedEventArgs, GattServiceProvider,
        GattServiceProviderAdvertisementStatusChangedEventArgs, GattWriteRequestedEventArgs,
    },
    Foundation::TypedEventHandler,
};

pub struct WinEventHandler {
    sender_tx: Sender<PeripheralEvent>,
    connected_clients: Arc<RwLock<HashMap<(Uuid, Uuid), Vec<String>>>>,
}

impl WinEventHandler {
    pub fn new(sender_tx: Sender<PeripheralEvent>) -> Self {
        Self {
            sender_tx,
            connected_clients: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn create_radio_listener(&self) -> TypedEventHandler<Radio, IInspectable> {
        let sender_tx: Sender<PeripheralEvent> = self.sender_tx.clone();

        return TypedEventHandler::new(
            move |originator: &Option<Radio>, _: &Option<IInspectable>| {
                let Some(radio) = originator else { return Ok(()) };
                let is_on = radio.State()? == RadioState::On;
                futures::executor::block_on(async {
                    if let Err(err) = sender_tx
                        .send(PeripheralEvent::StateUpdate { is_powered: is_on })
                        .await
                    {
                        log::error!("Error sending delegate event: {}", err);
                    }
                });
                Ok(())
            },
        );
    }

    pub fn create_advertisement_status_handler(
        &self,
    ) -> TypedEventHandler<
        GattServiceProvider,
        GattServiceProviderAdvertisementStatusChangedEventArgs,
    > {
        TypedEventHandler::new(move |originator: &Option<GattServiceProvider>, args: &Option<GattServiceProviderAdvertisementStatusChangedEventArgs>| {
            let (Some(service), Some(event_args)) = (originator, args) else { return Ok(()) };
            let status = event_args.Status()?;
            log::debug!("Advertisement Status: {:?}: Started: {:?}",
                to_uuid(&service.Service()?.Uuid()?),
                status == GattServiceProviderAdvertisementStatus::Started);
            Ok(())
        })
    }

    pub fn create_subscribe_handler(
        &self,
        service_uuid: Uuid,
    ) -> TypedEventHandler<GattLocalCharacteristic, IInspectable> {
        let connected_clients = Arc::clone(&self.connected_clients);
        let sender_tx: Sender<PeripheralEvent> = self.sender_tx.clone();

        TypedEventHandler::new(
            move |originator: &Option<GattLocalCharacteristic>, _: &Option<IInspectable>| {
                let Some(characteristic) = originator else { return Ok(()) };
                let characteristic_uuid = to_uuid(&characteristic.Uuid()?);

                let subscribed_clients: IVectorView<GattSubscribedClient> =
                    characteristic.SubscribedClients()?;

                let new_clients: Vec<String> = subscribed_clients
                    .into_iter()
                    .map(|client| client.Session().map(device_id_from_session))
                    .collect::<windows::core::Result<_>>()?;

                let mut old_clients_store = connected_clients.write().unwrap_or_else(|e| e.into_inner());
                let mut added_clients: Vec<String> = Vec::new();
                let mut removed_clients: Vec<String> = Vec::new();

                if let Some(old_clients) = old_clients_store
                    .get_mut(&(service_uuid, characteristic_uuid))
                {
                    for client in &new_clients {
                        if !old_clients.contains(client) {
                            added_clients.push(client.clone());
                        }
                    }
                    for client in old_clients.clone() {
                        if !new_clients.contains(&client) {
                            removed_clients.push(client.clone());
                        }
                    }

                    *old_clients = new_clients;
                } else {
                    old_clients_store
                        .insert((service_uuid, characteristic_uuid), new_clients.clone());
                    added_clients.extend(new_clients.clone());
                }

                drop(old_clients_store);
                // Update Newly added/removed clients
                futures::executor::block_on(async {
                    for client in added_clients {
                        if let Err(err) = sender_tx
                            .send(PeripheralEvent::CharacteristicSubscriptionUpdate {
                                request: PeripheralRequest {
                                    client,
                                    service: service_uuid,
                                    characteristic: characteristic_uuid,
                                },
                                subscribed: true,
                            })
                            .await
                        {
                            log::error!("Error sending delegate event: {}", err);
                        }
                    }

                    for client in removed_clients {
                        if let Err(err) = sender_tx
                            .send(PeripheralEvent::CharacteristicSubscriptionUpdate {
                                request: PeripheralRequest {
                                    client,
                                    service: service_uuid,
                                    characteristic: characteristic_uuid,
                                },
                                subscribed: false,
                            })
                            .await
                        {
                            log::error!("Error sending delegate event: {}", err);
                        }
                    }
                });
                Ok(())
            },
        )
    }

    pub fn create_read_handler(
        &mut self,
        service_uuid: Uuid,
    ) -> TypedEventHandler<GattLocalCharacteristic, GattReadRequestedEventArgs> {
        let sender_tx: Sender<PeripheralEvent> = self.sender_tx.clone();

        TypedEventHandler::new(
            move |originator: &Option<GattLocalCharacteristic>,
                  args: &Option<GattReadRequestedEventArgs>| {
                // Windows may revoke the session at any point during a role change.
                // Never unwind through a WinRT callback on a cancelled request.
                let (Some(characteristic), Some(event_args)) = (originator, args) else {
                    return Ok(());
                };
                if sender_tx.is_closed() {
                    return Ok(());
                }
                futures::executor::block_on(async {
                    let request = event_args.GetRequestAsync()?.await?;
                    let (resp_tx, resp_rx) = oneshot::channel::<ReadRequestResponse>();
                    let event = PeripheralEvent::ReadRequest {
                        request: PeripheralRequest {
                            client: device_id_from_session(event_args.Session()?),
                            service: service_uuid,
                            characteristic: to_uuid(&characteristic.Uuid()?),
                        },
                        offset: request.Offset()? as u64,
                        responder: resp_tx,
                    };
                    if sender_tx.send(event).await.is_ok() {
                        if let Ok(result) = resp_rx.await {
                            if result.response == RequestResponse::Success {
                                return request.RespondWithValue(&vec_to_buffer(result.value)?);
                            }
                            return request.RespondWithProtocolError(result.response.to_gatt_protocol_error());
                        }
                    }
                    request.RespondWithProtocolError(GattProtocolError::UnlikelyError()?)
                })
            },
        )
    }

    pub fn create_write_handler(
        &self,
        service_uuid: Uuid,
    ) -> TypedEventHandler<GattLocalCharacteristic, GattWriteRequestedEventArgs> {
        let sender_tx = self.sender_tx.clone();

        TypedEventHandler::new(
            move |originator: &Option<GattLocalCharacteristic>,
                  args: &Option<GattWriteRequestedEventArgs>| {
                // Windows may revoke the session at any point during a role change.
                // Never unwind through a WinRT callback on a cancelled request.
                let (Some(characteristic), Some(event_args)) = (originator, args) else {
                    return Ok(());
                };
                if sender_tx.is_closed() {
                    return Ok(());
                }
                futures::executor::block_on(async {
                    let request = event_args.GetRequestAsync()?.await?;
                    let (resp_tx, resp_rx) = oneshot::channel::<WriteRequestResponse>();
                    let event = PeripheralEvent::WriteRequest {
                        request: PeripheralRequest {
                            client: device_id_from_session(event_args.Session()?),
                            service: service_uuid,
                            characteristic: to_uuid(&characteristic.Uuid()?),
                        },
                        value: buffer_to_vec(&request.Value()?)?,
                        offset: request.Offset()? as u64,
                        responder: resp_tx,
                    };
                    if sender_tx.send(event).await.is_ok() {
                        if let Ok(result) = resp_rx.await {
                            if result.response == RequestResponse::Success {
                                return request.Respond();
                            }
                            return request.RespondWithProtocolError(result.response.to_gatt_protocol_error());
                        }
                    }
                    request.RespondWithProtocolError(GattProtocolError::UnlikelyError()?)
                })
            },
        )
    }
}

impl RequestResponse {
    fn to_gatt_protocol_error(self) -> u8 {
        let result = match self {
            RequestResponse::Success => Ok(0),
            RequestResponse::InvalidHandle => GattProtocolError::InvalidHandle(),
            RequestResponse::RequestNotSupported => GattProtocolError::RequestNotSupported(),
            RequestResponse::InvalidOffset => GattProtocolError::InvalidOffset(),
            RequestResponse::UnlikelyError => GattProtocolError::UnlikelyError(),
        };
        if let Ok(value) = result {
            return value;
        }
        return 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_callbacks_without_an_active_session_are_noops() {
        let (tx, rx) = tokio::sync::mpsc::channel(1);
        let mut handler = WinEventHandler::new(tx);
        let service = Uuid::nil();
        let read = handler.create_read_handler(service);
        let write = handler.create_write_handler(service);
        let subscribe = handler.create_subscribe_handler(service);
        let advertising = handler.create_advertisement_status_handler();
        let radio = handler.create_radio_listener();
        drop(rx);
        drop(handler);
        read.Invoke(None, None).unwrap();
        write.Invoke(None, None).unwrap();
        subscribe.Invoke(None, None).unwrap();
        advertising.Invoke(None, None).unwrap();
        radio.Invoke(None, None).unwrap();
    }
}
